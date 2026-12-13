//! Reads release-package metadata. Packages are treated as data: never executed,
//! never fully extracted; only one size-capped archive entry is read.

use regex::Regex;
use serde::{Deserialize, Serialize};
use std::fs::{self, File};
use std::io::{self, Cursor, Read};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

pub const MAX_PLIST_BYTES: u64 = 1024 * 1024;
pub const MAX_ICON_BYTES: u64 = 1024 * 1024;
const MAX_CAR_BYTES: u64 = 64 * 1024 * 1024;
const PNG_SIG: &[u8] = b"\x89PNG\r\n\x1a\n";
const MAX_TOOL_OUTPUT: u64 = 4 * 1024 * 1024;
const TOOL_TIMEOUT: Duration = Duration::from_secs(90);

pub const SRC_PACKAGE: &str = "package";
pub const SRC_FILENAME: &str = "filename";

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Field {
    pub value: String,
    pub source: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Meta {
    pub app_id: Option<Field>,
    pub app_name: Option<Field>,
    pub version: Option<Field>,
    pub build: Option<Field>,
    /// Why package metadata could not be read (tool missing, corrupt archive, permission).
    pub issue: Option<String>,
}

#[derive(Debug, Default, PartialEq)]
pub struct Pkg {
    pub id: Option<String>,
    pub name: Option<String>,
    pub version: Option<String>,
    pub build: Option<String>,
    /// APK: icon entry named by aapt (`application-icon-*`). IPA: icon set name (`CFBundleIconName`).
    pub icon_path: Option<String>,
}

#[derive(Clone, Debug, Default)]
pub struct Tools {
    pub aapt: Option<PathBuf>,
    pub bundletool: Option<PathBuf>,
}

pub fn format_of(path: &Path) -> Option<&'static str> {
    match path.extension()?.to_str()?.to_ascii_lowercase().as_str() {
        "apk" => Some("apk"),
        "aab" => Some("aab"),
        "ipa" => Some("ipa"),
        _ => None,
    }
}

pub fn io_message(e: &io::Error) -> String {
    if e.kind() == io::ErrorKind::PermissionDenied {
        "Izin akses ditolak oleh macOS. Beri akses di Pengaturan Sistem › Privasi & Keamanan › File & Folder.".into()
    } else {
        format!("Tidak bisa dibaca: {e}")
    }
}

/// Package metadata plus the app icon (PNG bytes) when one can be found.
pub fn read_meta(path: &Path, tools: &Tools) -> (Meta, Option<Vec<u8>>) {
    let pkg = match File::open(path) {
        Err(e) => Err(io_message(&e)),
        Ok(_) => match format_of(path) {
            Some("ipa") => read_ipa(path),
            Some("apk") => match &tools.aapt {
                Some(t) => read_apk(t, path),
                None => Err("aapt/aapt2 belum tersedia, metadata APK diambil dari nama file.".into()),
            },
            Some("aab") => match &tools.bundletool {
                Some(t) => read_aab(t, path),
                None => Err("bundletool belum tersedia, metadata AAB diambil dari nama file.".into()),
            },
            _ => Err("Format tidak dikenal".into()),
        },
    };
    let mut m = Meta::default();
    let hint = pkg.as_ref().ok().and_then(|p| p.icon_path.clone());
    let field = |v: Option<String>, source: &str| {
        v.map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .map(|value| Field { value, source: source.into() })
    };
    match pkg {
        Ok(p) => {
            m.app_id = field(p.id, SRC_PACKAGE);
            m.app_name = field(p.name, SRC_PACKAGE);
            m.version = field(p.version, SRC_PACKAGE);
            m.build = field(p.build, SRC_PACKAGE);
        }
        Err(e) => m.issue = Some(e),
    }
    // Fill only the gaps from the file name; an app ID is never guessed from it.
    let f = from_filename(path.file_name().and_then(|n| n.to_str()).unwrap_or(""));
    if m.app_name.is_none() {
        m.app_name = field(f.name, SRC_FILENAME);
    }
    if m.version.is_none() {
        m.version = field(f.version, SRC_FILENAME);
    }
    if m.build.is_none() {
        m.build = field(f.build, SRC_FILENAME);
    }
    let icon = format_of(path).and_then(|f| read_icon(path, f, hint.as_deref()));
    (m, icon)
}

/// Picks the largest icon PNG from the archive, reading only that entry (capped).
pub fn read_icon(path: &Path, format: &str, hint: Option<&str>) -> Option<Vec<u8>> {
    let mut zip = zip::ZipArchive::new(File::open(path).ok()?).ok()?;
    if format == "ipa" {
        return pick_png(&mut zip, |n| is_icon_name("ipa", n, None)).or_else(|| ipa_car_icon(&mut zip, hint.unwrap_or("AppIcon")));
    }
    pick_png(&mut zip, |n| is_icon_name(format, n, hint))
}

/// Modern Xcode compiles icons into the main bundle's Assets.car.
fn ipa_car_icon(zip: &mut zip::ZipArchive<File>, icon_name: &str) -> Option<Vec<u8>> {
    let plist = main_info_plist(zip.file_names())?;
    let car = format!("{}Assets.car", plist.strip_suffix("Info.plist")?);
    let f = zip.by_name(&car).ok()?;
    if f.size() > MAX_CAR_BYTES {
        return None;
    }
    let mut buf = Vec::new();
    f.take(MAX_CAR_BYTES).read_to_end(&mut buf).ok()?;
    crate::car::app_icon_png(&buf, icon_name)
}

fn pick_png(zip: &mut zip::ZipArchive<File>, wanted: impl Fn(&str) -> bool) -> Option<Vec<u8>> {
    let mut best: Option<(u64, usize)> = None;
    for i in 0..zip.len() {
        let f = zip.by_index_raw(i).ok()?;
        let s = f.size();
        if wanted(f.name()) && s <= MAX_ICON_BYTES && best.is_none_or(|(b, _)| s > b) {
            best = Some((s, i));
        }
    }
    let mut buf = Vec::new();
    zip.by_index(best?.1).ok()?.take(MAX_ICON_BYTES).read_to_end(&mut buf).ok()?;
    // shortcut: Xcode-crushed "CgBI" PNGs are skipped (browsers can't show them); un-crush if old IPAs need it.
    (buf.starts_with(PNG_SIG) && buf.get(12..16) != Some(b"CgBI")).then_some(buf)
}

fn is_icon_name(format: &str, name: &str, hint: Option<&str>) -> bool {
    if let Some(h) = hint {
        return name == h;
    }
    if format == "ipa" {
        // Only loose PNGs; icons compiled into Assets.car are not read.
        let p: Vec<&str> = name.split('/').collect();
        return p.len() == 3 && p[0] == "Payload" && p[1].ends_with(".app") && p[2].starts_with("AppIcon") && p[2].ends_with(".png");
    }
    let n = name.strip_prefix("base/").unwrap_or(name);
    n.starts_with("res/mipmap") && n.ends_with("/ic_launcher.png")
}

/// `abanggas-customer-20261209-132937-v3.3.1+107.apk` → name, version, build.
pub fn from_filename(name: &str) -> Pkg {
    static VER: OnceLock<Regex> = OnceLock::new();
    static CUT: OnceLock<Regex> = OnceLock::new();
    let ver = VER.get_or_init(|| Regex::new(r"(?i)(?:^|[-_ ])v?(\d+(?:\.\d+)+)(?:\+(\d+))?").unwrap());
    let cut = CUT.get_or_init(|| Regex::new(r"(?i)[-_ ](?:\d{8}|v?\d+\.)").unwrap());
    let stem = Path::new(name).file_stem().and_then(|s| s.to_str()).unwrap_or(name);
    let mut p = Pkg::default();
    if let Some(c) = ver.captures(stem) {
        p.version = Some(c[1].to_string());
        p.build = c.get(2).map(|m| m.as_str().to_string());
    }
    let end = cut.find(stem).map_or(stem.len(), |m| m.start());
    let n = stem[..end].trim_matches(|c| c == '-' || c == '_' || c == ' ');
    p.name = Some(n.to_string()).filter(|s| !s.is_empty());
    p
}

// ---------- iOS ----------

/// The main app's Info.plist sits exactly at `Payload/<X>.app/Info.plist`;
/// deeper ones belong to frameworks, bundles and extensions.
pub fn main_info_plist<'a>(names: impl Iterator<Item = &'a str>) -> Option<String> {
    let mut c: Vec<&str> = names
        .filter(|n| {
            let p: Vec<&str> = n.split('/').collect();
            p.len() == 3 && p[0] == "Payload" && p[1].ends_with(".app") && p[2] == "Info.plist"
        })
        .collect();
    c.sort();
    c.first().map(|s| s.to_string())
}

pub fn read_ipa(path: &Path) -> Result<Pkg, String> {
    let f = File::open(path).map_err(|e| io_message(&e))?;
    let mut zip = zip::ZipArchive::new(f).map_err(|e| format!("Arsip IPA rusak atau bukan ZIP: {e}"))?;
    let name = main_info_plist(zip.file_names()).ok_or("Info.plist bundle utama tidak ditemukan di Payload/")?;
    let entry = zip.by_name(&name).map_err(|e| format!("Info.plist tidak bisa dibaca: {e}"))?;
    if entry.size() > MAX_PLIST_BYTES {
        return Err("Info.plist terlalu besar, dilewati.".into());
    }
    let mut buf = Vec::new();
    entry
        .take(MAX_PLIST_BYTES)
        .read_to_end(&mut buf)
        .map_err(|e| format!("Info.plist rusak: {e}"))?;
    parse_info_plist(&buf)
}

/// Accepts both XML and binary plists.
pub fn parse_info_plist(bytes: &[u8]) -> Result<Pkg, String> {
    let v = plist::Value::from_reader(Cursor::new(bytes)).map_err(|e| format!("Info.plist tidak valid: {e}"))?;
    let d = v.as_dictionary().ok_or("Info.plist bukan dictionary")?;
    let s = |k: &str| d.get(k).and_then(|v| v.as_string()).map(str::to_string);
    Ok(Pkg {
        id: s("CFBundleIdentifier"),
        name: s("CFBundleDisplayName").or_else(|| s("CFBundleName")),
        version: s("CFBundleShortVersionString"),
        build: s("CFBundleVersion"),
        icon_path: d
            .get("CFBundleIcons")
            .and_then(|v| v.as_dictionary()?.get("CFBundlePrimaryIcon")?.as_dictionary()?.get("CFBundleIconName")?.as_string())
            .map(str::to_string),
    })
}

// ---------- Android ----------

pub fn read_apk(tool: &Path, path: &Path) -> Result<Pkg, String> {
    let mut cmd = Command::new(tool);
    cmd.args(["dump", "badging"]).arg(path);
    parse_badging(&run_tool(cmd)?)
}

pub fn parse_badging(out: &str) -> Result<Pkg, String> {
    let mut p = Pkg::default();
    let mut icon_dpi = 0;
    for line in out.lines() {
        if line.starts_with("package:") {
            p.id = quoted_attr(line, "name", '\'');
            p.build = quoted_attr(line, "versionCode", '\'');
            p.version = quoted_attr(line, "versionName", '\'');
        } else if let Some(rest) = line.strip_prefix("application-label:") {
            p.name = rest.trim().trim_matches('\'').to_string().into();
        } else if let Some(rest) = line.strip_prefix("application-icon-") {
            // `application-icon-640:'res/x.png'`: keep the highest density PNG.
            if let Some((dpi, v)) = rest.split_once(':') {
                let v = v.trim().trim_matches('\'');
                let dpi: u32 = dpi.parse().unwrap_or(0);
                if v.ends_with(".png") && dpi >= icon_dpi {
                    icon_dpi = dpi;
                    p.icon_path = Some(v.to_string());
                }
            }
        }
    }
    if p.id.is_none() {
        return Err("Output aapt tidak berisi package.".into());
    }
    Ok(p)
}

pub fn read_aab(tool: &Path, path: &Path) -> Result<Pkg, String> {
    let mut cmd = if tool.extension().is_some_and(|e| e.eq_ignore_ascii_case("jar")) {
        let mut c = Command::new(java());
        c.arg("-jar").arg(tool);
        c
    } else {
        Command::new(tool)
    };
    cmd.args(["dump", "manifest"]).arg(format!("--bundle={}", path.display()));
    parse_manifest_xml(&run_tool(cmd)?)
}

pub fn parse_manifest_xml(out: &str) -> Result<Pkg, String> {
    let start = out.find("<manifest").ok_or("Output bundletool tidak berisi <manifest>.")?;
    let tag = &out[start..];
    let tag = &tag[..tag.find('>').unwrap_or(tag.len())];
    let p = Pkg {
        id: quoted_attr(tag, "package", '"'),
        version: quoted_attr(tag, "android:versionName", '"'),
        build: quoted_attr(tag, "android:versionCode", '"'),
        ..Default::default()
    };
    if p.id.is_none() {
        return Err("Manifest tidak berisi package.".into());
    }
    Ok(p)
}

/// Finds `key='v'` (or `"v"`) where the key is preceded by whitespace, so
/// `name` does not match `versionName`.
fn quoted_attr(s: &str, key: &str, q: char) -> Option<String> {
    let pat = format!("{key}={q}");
    let mut from = 0;
    while let Some(i) = s[from..].find(&pat) {
        let at = from + i;
        if at > 0 && s[..at].ends_with(char::is_whitespace) {
            let rest = &s[at + pat.len()..];
            return rest.find(q).map(|end| rest[..end].to_string());
        }
        from = at + pat.len();
    }
    None
}

fn java() -> PathBuf {
    std::env::var_os("JAVA_HOME")
        .map(|h| PathBuf::from(h).join("bin/java"))
        .filter(|p| p.is_file())
        .unwrap_or_else(|| PathBuf::from("/usr/bin/java"))
}

/// Runs a metadata tool with a timeout and a cap on captured output.
fn run_tool(cmd: Command) -> Result<String, String> {
    run_with_timeout(cmd, TOOL_TIMEOUT)
}

/// Runs a process with a timeout and a cap on captured output. On failure the
/// error carries the most useful line of stderr (or stdout, e.g. altool's JSON).
pub fn run_with_timeout(mut cmd: Command, timeout: Duration) -> Result<String, String> {
    cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = cmd.spawn().map_err(|e| format!("Tool metadata gagal dijalankan: {e}"))?;
    let out = child.stdout.take().unwrap();
    let err = child.stderr.take().unwrap();
    let ho = std::thread::spawn(move || {
        let mut b = Vec::new();
        let _ = out.take(MAX_TOOL_OUTPUT).read_to_end(&mut b);
        b
    });
    let he = std::thread::spawn(move || {
        let mut b = Vec::new();
        let _ = err.take(64 * 1024).read_to_end(&mut b);
        b
    });
    let deadline = Instant::now() + timeout;
    let status = loop {
        match child.try_wait() {
            Ok(Some(s)) => break s,
            Ok(None) if Instant::now() > deadline => {
                let _ = child.kill();
                let _ = child.wait();
                return Err("Proses melebihi batas waktu.".into());
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(20)),
            Err(e) => return Err(format!("Tool metadata gagal: {e}")),
        }
    };
    let o = ho.join().unwrap_or_default();
    let e = he.join().unwrap_or_default();
    if !status.success() {
        let msg = format!("{}\n{}", String::from_utf8_lossy(&e), String::from_utf8_lossy(&o));
        let line = msg.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("tanpa pesan");
        return Err(format!("Gagal: {}", line.chars().take(400).collect::<String>()));
    }
    Ok(String::from_utf8_lossy(&o).into_owned())
}

// ---------- tool detection ----------

fn find_in_path(names: &[&str]) -> Option<PathBuf> {
    // GUI apps do not inherit the shell PATH, so also check Homebrew locations.
    let mut dirs: Vec<PathBuf> = std::env::var_os("PATH").map(|p| std::env::split_paths(&p).collect()).unwrap_or_default();
    dirs.extend(["/opt/homebrew/bin", "/usr/local/bin"].map(PathBuf::from));
    dirs.iter().flat_map(|d| names.iter().map(move |n| d.join(n))).find(|p| p.is_file())
}

pub fn detect_aapt() -> Option<PathBuf> {
    let mut sdks: Vec<PathBuf> = ["ANDROID_HOME", "ANDROID_SDK_ROOT"]
        .iter()
        .filter_map(std::env::var_os)
        .map(PathBuf::from)
        .collect();
    if let Some(h) = std::env::var_os("HOME") {
        sdks.push(PathBuf::from(h).join("Library/Android/sdk"));
    }
    for sdk in sdks {
        let Ok(rd) = fs::read_dir(sdk.join("build-tools")) else { continue };
        // shortcut: lexical sort of build-tools versions, fine while all are 2-digit majors.
        let mut vs: Vec<PathBuf> = rd.flatten().map(|e| e.path()).collect();
        vs.sort();
        for v in vs.iter().rev() {
            for n in ["aapt2", "aapt"] {
                if v.join(n).is_file() {
                    return Some(v.join(n));
                }
            }
        }
    }
    find_in_path(&["aapt2", "aapt"])
}

pub fn detect_bundletool() -> Option<PathBuf> {
    find_in_path(&["bundletool"])
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn info_dict(id: &str, ver: &str, build: &str) -> plist::Value {
        let mut d = plist::Dictionary::new();
        d.insert("CFBundleIdentifier".into(), id.into());
        d.insert("CFBundleDisplayName".into(), "AbangGas".into());
        d.insert("CFBundleShortVersionString".into(), ver.into());
        d.insert("CFBundleVersion".into(), build.into());
        plist::Value::Dictionary(d)
    }

    fn zip_with(path: &Path, files: &[(&str, Vec<u8>)]) {
        let mut z = zip::ZipWriter::new(File::create(path).unwrap());
        for (n, b) in files {
            z.start_file(*n, zip::write::SimpleFileOptions::default()).unwrap();
            z.write_all(b).unwrap();
        }
        z.finish().unwrap();
    }

    #[test]
    fn plist_xml_and_binary() {
        let v = info_dict("com.abanggas.customer", "3.3.1", "107");
        let mut xml = Vec::new();
        v.to_writer_xml(&mut xml).unwrap();
        let mut bin = Vec::new();
        v.to_writer_binary(&mut bin).unwrap();
        assert!(bin.starts_with(b"bplist"));
        for b in [xml, bin] {
            let p = parse_info_plist(&b).unwrap();
            assert_eq!(p.id.as_deref(), Some("com.abanggas.customer"));
            assert_eq!(p.version.as_deref(), Some("3.3.1"));
            assert_eq!(p.build.as_deref(), Some("107"));
            assert_eq!(p.name.as_deref(), Some("AbangGas"));
        }
    }

    #[test]
    fn ipa_picks_main_bundle_not_extensions() {
        let dir = tempfile::tempdir().unwrap();
        let ipa = dir.path().join("x.ipa");
        let bin = |id: &str, b: &str| {
            let mut v = Vec::new();
            info_dict(id, "9.9.9", b).to_writer_binary(&mut v).unwrap();
            v
        };
        zip_with(
            &ipa,
            &[
                ("Payload/Runner.app/Frameworks/Flutter.framework/Info.plist", bin("io.flutter", "1")),
                ("Payload/Runner.app/PlugIns/Share.appex/Info.plist", bin("com.x.share", "2")),
                ("Payload/Runner.app/Info.plist", bin("com.x.main", "107")),
                ("Payload/Runner.app/Runner", vec![0; 10]),
            ],
        );
        let p = read_ipa(&ipa).unwrap();
        assert_eq!(p.id.as_deref(), Some("com.x.main"));
        assert_eq!(p.build.as_deref(), Some("107"));
    }

    #[test]
    fn corrupt_archive_falls_back_to_filename() {
        let dir = tempfile::tempdir().unwrap();
        let ipa = dir.path().join("abanggas-customer-20261209-132937-v3.3.1+107.ipa");
        fs::write(&ipa, b"not a zip at all").unwrap();
        let (m, icon) = read_meta(&ipa, &Tools::default());
        assert!(icon.is_none());
        assert!(m.issue.unwrap().contains("rusak"));
        assert_eq!(m.app_id, None);
        assert_eq!(m.version, Some(Field { value: "3.3.1".into(), source: SRC_FILENAME.into() }));
        assert_eq!(m.build.unwrap().value, "107");
        assert_eq!(m.app_name.unwrap().value, "abanggas-customer");
    }

    #[test]
    fn ipa_without_main_plist_reports_issue() {
        let dir = tempfile::tempdir().unwrap();
        let ipa = dir.path().join("a.ipa");
        zip_with(&ipa, &[("Payload/Runner.app/Frameworks/F.framework/Info.plist", vec![1])]);
        assert!(read_ipa(&ipa).unwrap_err().contains("bundle utama"));
    }

    #[test]
    fn filename_fallback() {
        let p = from_filename("abanggas-customer-20261209-132937-v3.3.1+107.apk");
        assert_eq!(
            p,
            Pkg { id: None, name: Some("abanggas-customer".into()), version: Some("3.3.1".into()), build: Some("107".into()), icon_path: None }
        );
        let p = from_filename("random.apk");
        assert_eq!((p.version, p.build, p.name.as_deref()), (None, None, Some("random")));
        let p = from_filename("BVP_Agent_v3.3.2_debug.apk");
        assert_eq!((p.name.as_deref(), p.version.as_deref(), p.build), (Some("BVP_Agent"), Some("3.3.2"), None));
    }

    #[test]
    fn missing_tools_fill_from_filename() {
        let dir = tempfile::tempdir().unwrap();
        for ext in ["apk", "aab"] {
            let f = dir.path().join(format!("abanggas-agen-20261207-162117-v1.6.0+53.{ext}"));
            fs::write(&f, b"PK").unwrap();
            let (m, _) = read_meta(&f, &Tools::default());
            assert!(m.issue.unwrap().contains("belum tersedia"));
            assert_eq!(m.build.unwrap(), Field { value: "53".into(), source: SRC_FILENAME.into() });
        }
    }

    #[test]
    fn badging_and_manifest_parsing() {
        let b = "package: name='com.abanggas.customer' versionCode='107' versionName='3.3.1' platformBuildVersionName='14'\napplication-label:'AbangGas'\n";
        let p = parse_badging(b).unwrap();
        assert_eq!(p.id.as_deref(), Some("com.abanggas.customer"));
        assert_eq!((p.version.as_deref(), p.build.as_deref()), (Some("3.3.1"), Some("107")));
        assert_eq!(p.name.as_deref(), Some("AbangGas"));
        let x = r#"<manifest xmlns:android="http://schemas.android.com/apk/res/android" android:versionCode="55" android:versionName="1.6.2" package="com.abanggas.agen"><application/></manifest>"#;
        let p = parse_manifest_xml(x).unwrap();
        assert_eq!((p.id.as_deref(), p.version.as_deref(), p.build.as_deref()), (Some("com.abanggas.agen"), Some("1.6.2"), Some("55")));
        assert!(parse_badging("garbage").is_err());
        let b = "package: name='a.b' versionCode='1'\napplication-icon-160:'res/s.png'\napplication-icon-640:'res/9X.png'\napplication-icon-65534:'res/a.xml'\n";
        assert_eq!(parse_badging(b).unwrap().icon_path.as_deref(), Some("res/9X.png"));
    }

    fn png(tag: &[u8]) -> Vec<u8> {
        [PNG_SIG, b"\0\0\0\x0dIHDR", tag].concat()
    }

    #[test]
    fn icons_largest_png_and_skips() {
        let dir = tempfile::tempdir().unwrap();
        let aab = dir.path().join("x.aab");
        let big = [png(b"xxxh"), vec![0; 100]].concat();
        zip_with(
            &aab,
            &[
                ("base/res/mipmap-mdpi-v4/ic_launcher.png", png(b"mdpi")),
                ("base/res/mipmap-xxxhdpi-v4/ic_launcher.png", big.clone()),
                ("base/res/mipmap-xxxhdpi-v4/ic_launcher_round.png", vec![0; 500]),
            ],
        );
        assert_eq!(read_icon(&aab, "aab", None), Some(big));
        // Obfuscated APK: only the aapt hint finds it.
        let apk = dir.path().join("x.apk");
        zip_with(&apk, &[("res/9X.png", png(b"obfs"))]);
        assert_eq!(read_icon(&apk, "apk", None), None);
        assert_eq!(read_icon(&apk, "apk", Some("res/9X.png")), Some(png(b"obfs")));
        // IPA: loose AppIcon PNG works, CgBI-crushed and Assets.car-only do not.
        let ipa = dir.path().join("x.ipa");
        let mut crushed = PNG_SIG.to_vec();
        crushed.extend_from_slice(b"\0\0\0\x04CgBI");
        zip_with(&ipa, &[("Payload/R.app/AppIcon60x60@2x.png", png(b"ok  ")), ("Payload/R.app/Assets.car", vec![1; 10])]);
        assert_eq!(read_icon(&ipa, "ipa", None), Some(png(b"ok  ")));
        zip_with(&ipa, &[("Payload/R.app/AppIcon60x60@2x.png", crushed)]);
        assert_eq!(read_icon(&ipa, "ipa", None), None);
    }

    /// Fixture: a fake aapt script exercises the real process path.
    #[test]
    fn apk_via_tool_fixture() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let tool = dir.path().join("aapt2");
        fs::write(&tool, "#!/bin/sh\necho \"package: name='com.fixture.app' versionCode='42' versionName='2.0.0'\"\n").unwrap();
        fs::set_permissions(&tool, fs::Permissions::from_mode(0o755)).unwrap();
        let apk = dir.path().join("other-v9.9.9+1.apk");
        fs::write(&apk, b"PK").unwrap();
        let (m, _) = read_meta(&apk, &Tools { aapt: Some(tool), bundletool: None });
        assert_eq!(m.issue, None);
        assert_eq!(m.version.unwrap(), Field { value: "2.0.0".into(), source: SRC_PACKAGE.into() });
        assert_eq!(m.build.unwrap().value, "42");
        assert_eq!(m.app_name.unwrap().source, SRC_FILENAME);
    }
}


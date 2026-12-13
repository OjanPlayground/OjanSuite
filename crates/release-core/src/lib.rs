pub mod car;
pub mod meta;
pub mod upload;

use meta::{Meta, Tools};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use walkdir::WalkDir;

const MAX_NOTE: usize = 2000;
const KEYCHAIN_SERVICE: &str = "com.ojan.release";
const KC_PLAY: &str = "play-service-account";
const KC_ASC: &str = "app-store-connect-p8";

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub roots: Vec<String>,
    pub files: Vec<String>,
    pub aapt_path: Option<String>,
    pub bundletool_path: Option<String>,
    /// app key (package/bundle ID, or file-name app name) → user alias.
    pub aliases: BTreeMap<String, String>,
    /// Secrets live in the Keychain; only these non-secret labels are stored here.
    pub play_account: Option<String>,
    pub asc_key_id: Option<String>,
    pub asc_issuer_id: Option<String>,
    /// app key → Play package name last used for upload.
    pub play_packages: BTreeMap<String, String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Manual {
    pub version: Option<String>,
    pub build: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Entry {
    pub path: String,
    pub file_name: String,
    pub format: String,
    pub size: u64,
    pub modified: i64,
    pub missing: bool,
    pub meta: Meta,
    pub manual: Manual,
    pub note: String,
    /// Key into `Store.icons`.
    pub icon: Option<String>,
    pub uploads: Vec<UploadRecord>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct UploadRecord {
    pub target: String,
    pub at: i64,
    pub ok: bool,
    pub message: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Problem {
    pub path: String,
    pub message: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Report {
    pub finished_at: i64,
    pub found: usize,
    pub reread: usize,
    pub missing: usize,
    pub problems: Vec<Problem>,
}

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Store {
    settings: Settings,
    entries: BTreeMap<String, Entry>,
    report: Option<Report>,
    /// icon key → PNG data URL, shared by entries with the same icon.
    icons: BTreeMap<String, String>,
}

fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

fn icon_key(b: &[u8]) -> String {
    // FNV-1a: stable across Rust versions, enough to dedupe icons.
    let h = b.iter().fold(0xcbf29ce484222325u64, |h, &x| (h ^ x as u64).wrapping_mul(0x100000001b3));
    format!("{h:016x}")
}

fn skip_dir(e: &walkdir::DirEntry) -> bool {
    e.file_type().is_dir() && e.file_name().to_str().is_some_and(|n| n.starts_with('.') || n == "node_modules")
}

fn covered(s: &Settings, path: &str) -> bool {
    s.files.iter().any(|f| f == path) || s.roots.iter().any(|r| Path::new(path).starts_with(r))
}

/// Walks the chosen roots (symlinks are not followed) and refreshes entries.
/// Files that vanished keep their record and are flagged `missing`.
pub fn scan(
    settings: &Settings,
    tools: &Tools,
    old: &BTreeMap<String, Entry>,
    mut progress: impl FnMut(usize, usize, &str),
) -> (BTreeMap<String, Entry>, Report, BTreeMap<String, String>) {
    let mut report = Report::default();
    let mut found: BTreeSet<PathBuf> = BTreeSet::new();
    // Paths we could not list: entries under them are not marked missing.
    let mut unreadable: Vec<PathBuf> = Vec::new();

    for root in &settings.roots {
        let rp = Path::new(root);
        if !rp.is_dir() {
            report.problems.push(Problem { path: root.clone(), message: "Folder tidak ditemukan.".into() });
            continue;
        }
        let walker = WalkDir::new(rp).follow_links(false).into_iter().filter_entry(|e| e.depth() == 0 || !skip_dir(e));
        for item in walker {
            match item {
                Ok(e) => {
                    if e.file_type().is_file() && meta::format_of(e.path()).is_some() {
                        found.insert(e.into_path());
                    }
                }
                Err(err) => {
                    let p = err.path().map(Path::to_path_buf).unwrap_or_else(|| rp.to_path_buf());
                    let message = err.io_error().map_or_else(|| err.to_string(), meta::io_message);
                    report.problems.push(Problem { path: p.display().to_string(), message });
                    unreadable.push(p);
                }
            }
        }
    }
    for f in &settings.files {
        if Path::new(f).is_file() {
            found.insert(PathBuf::from(f));
        }
    }

    let total = found.len();
    let mut entries = old.clone();
    let mut icons = BTreeMap::new();
    for (i, p) in found.iter().enumerate() {
        let key = p.to_string_lossy().into_owned();
        progress(i, total, &key);
        let prev = old.get(&key);
        let mut e = prev.cloned().unwrap_or_else(|| Entry {
            path: key.clone(),
            file_name: p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
            format: meta::format_of(p).unwrap_or("").into(),
            ..Default::default()
        });
        e.missing = false;
        let (size, modified) = fs::metadata(p).map_or((0, 0), |md| {
            let m = md.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs() as i64);
            (md.len(), m)
        });
        // Files whose metadata failed are retried every scan (tool may be configured now).
        let unchanged = prev.is_some_and(|o| !o.missing && o.size == size && o.modified == modified && o.meta.issue.is_none() && o.icon.is_some());
        e.size = size;
        e.modified = modified;
        if !unchanged {
            let (m, icon) = meta::read_meta(p, tools);
            e.meta = m;
            e.icon = icon.map(|b| {
                use base64::Engine;
                let k = icon_key(&b);
                icons.insert(k.clone(), format!("data:image/png;base64,{}", base64::engine::general_purpose::STANDARD.encode(&b)));
                k
            });
            report.reread += 1;
        }
        entries.insert(key, e);
    }
    progress(total, total, "");

    for (k, e) in entries.iter_mut() {
        let p = Path::new(k);
        if !found.contains(p) && !unreadable.iter().any(|u| p.starts_with(u)) {
            e.missing = true;
        }
    }
    report.found = total;
    report.missing = entries.values().filter(|e| e.missing).count();
    report.finished_at = now();
    (entries, report, icons)
}

// ---------- catalog state (shared by the Tauri shell) ----------

pub struct Catalog {
    store: Mutex<Store>,
    scanning: AtomicBool,
    uploading: AtomicBool,
    file: PathBuf,
}

pub fn tools_for(s: &Settings) -> Tools {
    Tools {
        aapt: s.aapt_path.as_ref().map(PathBuf::from).or_else(meta::detect_aapt),
        bundletool: s.bundletool_path.as_ref().map(PathBuf::from).or_else(meta::detect_bundletool),
    }
}

#[derive(Serialize)]
pub struct ToolStatus {
    pub aapt: Option<String>,
    pub bundletool: Option<String>,
}

#[derive(Serialize)]
pub struct Snapshot {
    pub entries: Vec<Entry>,
    pub settings: Settings,
    pub report: Option<Report>,
    pub scanning: bool,
    pub tools: ToolStatus,
    pub suggested: Vec<String>,
    pub icons: BTreeMap<String, String>,
    pub uploading: bool,
}

/// A validated upload, ready to run on a worker thread.
pub struct UploadJob {
    pub path: String,
    pub target: String,
    package: Option<String>,
    status: Option<String>,
    settings: Settings,
    tmp_root: PathBuf,
}

fn clean(v: Option<String>) -> Option<String> {
    v.map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
}

fn keychain(account: &str) -> Result<keyring::Entry, String> {
    keyring::Entry::new(KEYCHAIN_SERVICE, account).map_err(|e| format!("Keychain: {e}"))
}

fn read_small(path: &str, max: u64) -> Result<String, String> {
    let f = fs::File::open(path).map_err(|e| meta::io_message(&e))?;
    let mut s = String::new();
    std::io::Read::read_to_string(&mut std::io::Read::take(f, max), &mut s).map_err(|_| "File bukan teks.".to_string())?;
    Ok(s)
}

fn load_store(file: &Path) -> Store {
    let Ok(bytes) = fs::read(file) else { return Store::default() };
    serde_json::from_slice(&bytes).unwrap_or_else(|_| {
        // Keep the unreadable catalog aside instead of overwriting it.
        let _ = fs::rename(file, file.with_extension(format!("corrupt-{}.json", now())));
        Store::default()
    })
}

impl Catalog {
    /// Loads `catalog.json` from `dir` (created if missing).
    pub fn open(dir: &Path) -> std::io::Result<Self> {
        fs::create_dir_all(dir)?;
        let file = dir.join("catalog.json");
        Ok(Self { store: Mutex::new(load_store(&file)), scanning: AtomicBool::new(false), uploading: AtomicBool::new(false), file })
    }

    fn lock(&self) -> MutexGuard<'_, Store> {
        self.store.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Write-then-rename so a crash never leaves a half-written catalog.
    fn save(&self, s: &mut Store) -> Result<(), String> {
        let used: BTreeSet<String> = s.entries.values().filter_map(|e| e.icon.clone()).collect();
        s.icons.retain(|k, _| used.contains(k));
        let tmp = self.file.with_extension("json.tmp");
        let data = serde_json::to_vec_pretty(s).map_err(|e| e.to_string())?;
        fs::write(&tmp, data).and_then(|_| fs::rename(&tmp, &self.file)).map_err(|e| format!("Gagal menyimpan katalog: {e}"))
    }

    pub fn snapshot(&self) -> Snapshot {
        let s = self.lock();
        let t = tools_for(&s.settings);
        let home = PathBuf::from(std::env::var_os("HOME").unwrap_or_default());
        Snapshot {
            entries: s.entries.values().cloned().collect(),
            settings: s.settings.clone(),
            report: s.report.clone(),
            scanning: self.scanning.load(Ordering::SeqCst),
            tools: ToolStatus {
                aapt: t.aapt.map(|p| p.display().to_string()),
                bundletool: t.bundletool.map(|p| p.display().to_string()),
            },
            icons: s.icons.clone(),
            uploading: self.uploading.load(Ordering::SeqCst),
            suggested: ["Desktop", "Downloads"].iter().map(|d| home.join(d)).filter(|p| p.is_dir()).map(|p| p.display().to_string()).collect(),
        }
    }

    fn mutate(&self, f: impl FnOnce(&mut Store) -> Result<(), String>) -> Result<Snapshot, String> {
        {
            let mut s = self.lock();
            f(&mut s)?;
            self.save(&mut s)?;
        }
        Ok(self.snapshot())
    }

    pub fn add_sources(&self, folders: Vec<String>, files: Vec<String>) -> Result<Snapshot, String> {
        self.mutate(|s| {
            for f in folders {
                if !Path::new(&f).is_dir() {
                    return Err(format!("Bukan folder: {f}"));
                }
                if !s.settings.roots.contains(&f) {
                    s.settings.roots.push(f);
                }
            }
            for f in files {
                if !Path::new(&f).is_file() || meta::format_of(Path::new(&f)).is_none() {
                    return Err(format!("Bukan file APK, AAB, atau IPA: {f}"));
                }
                if !s.settings.files.contains(&f) {
                    s.settings.files.push(f);
                }
            }
            Ok(())
        })
    }

    pub fn remove_source(&self, path: String) -> Result<Snapshot, String> {
        self.mutate(|s| {
            s.settings.roots.retain(|r| r != &path);
            s.settings.files.retain(|f| f != &path);
            let settings = s.settings.clone();
            s.entries.retain(|k, _| covered(&settings, k));
            Ok(())
        })
    }

    /// Claims the scan slot; `Err` if a scan already runs. Pair with `run_scan`.
    pub fn begin_scan(&self) -> Result<(), String> {
        if self.scanning.swap(true, Ordering::SeqCst) {
            return Err("Pemindaian sedang berjalan.".into());
        }
        Ok(())
    }

    /// Blocking scan after `begin_scan`; always releases the scan slot.
    pub fn run_scan(&self, progress: impl FnMut(usize, usize, &str)) {
        let (settings, old) = {
            let s = self.lock();
            (s.settings.clone(), s.entries.clone())
        };
        let tools = tools_for(&settings);
        let (entries, report, icons) = scan(&settings, &tools, &old, progress);
        {
            let mut s = self.lock();
            // Keep notes/manual values typed during the scan, and drop sources removed meanwhile.
            let mut merged = BTreeMap::new();
            for (k, mut e) in entries {
                if !covered(&s.settings, &k) {
                    continue;
                }
                if let Some(cur) = s.entries.get(&k) {
                    e.note = cur.note.clone();
                    e.manual = cur.manual.clone();
                    e.uploads = cur.uploads.clone();
                }
                merged.insert(k, e);
            }
            s.entries = merged;
            s.report = Some(report);
            s.icons.extend(icons);
            if let Err(e) = self.save(&mut s) {
                eprintln!("{e}");
            }
        }
        self.scanning.store(false, Ordering::SeqCst);
    }

    pub fn set_note(&self, path: String, note: String) -> Result<Snapshot, String> {
        self.mutate(|s| {
            let e = s.entries.get_mut(&path).ok_or("File tidak ada di katalog.")?;
            e.note = note.trim().chars().take(MAX_NOTE).collect();
            Ok(())
        })
    }

    pub fn set_manual(&self, path: String, version: Option<String>, build: Option<String>) -> Result<Snapshot, String> {
        self.mutate(|s| {
            let e = s.entries.get_mut(&path).ok_or("File tidak ada di katalog.")?;
            e.manual = Manual { version: clean(version), build: clean(build) };
            Ok(())
        })
    }

    pub fn set_alias(&self, key: String, alias: Option<String>) -> Result<Snapshot, String> {
        self.mutate(|s| {
            match clean(alias) {
                Some(a) => s.settings.aliases.insert(key, a),
                None => s.settings.aliases.remove(&key),
            };
            Ok(())
        })
    }

    pub fn set_tool_path(&self, kind: String, path: Option<String>) -> Result<Snapshot, String> {
        let path = clean(path);
        if let Some(p) = &path {
            if !Path::new(p).is_file() {
                return Err(format!("File tool tidak ditemukan: {p}"));
            }
        }
        self.mutate(|s| {
            match kind.as_str() {
                "aapt" => s.settings.aapt_path = path,
                "bundletool" => s.settings.bundletool_path = path,
                _ => return Err("Jenis tool tidak dikenal.".into()),
            }
            Ok(())
        })
    }

    /// Only paths already in the catalog may be revealed or copied.
    pub fn catalog_path(&self, path: &str) -> Result<(), String> {
        if !self.lock().entries.contains_key(path) {
            return Err("File tidak ada di katalog.".into());
        }
        Ok(())
    }

    pub fn reveal(&self, path: &str) -> Result<(), String> {
        self.catalog_path(path)?;
        if !Path::new(path).exists() {
            return Err("File tidak ditemukan di lokasi ini.".into());
        }
        Command::new("/usr/bin/open").arg("-R").arg(path).status().map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn copy_path(&self, path: &str) -> Result<(), String> {
        self.catalog_path(path)?;
        let mut child = Command::new("/usr/bin/pbcopy").stdin(Stdio::piped()).spawn().map_err(|e| e.to_string())?;
        child.stdin.take().ok_or("Clipboard tidak tersedia.")?.write_all(path.as_bytes()).map_err(|e| e.to_string())?;
        child.wait().map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn set_play_credentials(&self, path: String) -> Result<Snapshot, String> {
        let json = read_small(&path, 64 * 1024)?;
        let email = upload::play_account(&json)?;
        keychain(KC_PLAY)?.set_password(&json).map_err(|e| format!("Gagal menyimpan ke Keychain: {e}"))?;
        self.mutate(|s| {
            s.settings.play_account = Some(email);
            Ok(())
        })
    }

    pub fn set_asc_credentials(&self, key_id: String, issuer_id: String, path: String) -> Result<Snapshot, String> {
        let (key_id, issuer_id) = (key_id.trim().to_string(), issuer_id.trim().to_string());
        let p8 = read_small(&path, 16 * 1024)?;
        upload::validate_asc(&key_id, &issuer_id, &p8)?;
        keychain(KC_ASC)?.set_password(&p8).map_err(|e| format!("Gagal menyimpan ke Keychain: {e}"))?;
        self.mutate(|s| {
            s.settings.asc_key_id = Some(key_id);
            s.settings.asc_issuer_id = Some(issuer_id);
            Ok(())
        })
    }

    pub fn clear_credentials(&self, kind: String) -> Result<Snapshot, String> {
        let account = match kind.as_str() {
            "play" => KC_PLAY,
            "asc" => KC_ASC,
            _ => return Err("Jenis akun tidak dikenal.".into()),
        };
        match keychain(account)?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => {}
            Err(e) => return Err(format!("Gagal menghapus dari Keychain: {e}")),
        }
        self.mutate(|s| {
            if kind == "play" {
                s.settings.play_account = None;
            } else {
                s.settings.asc_key_id = None;
                s.settings.asc_issuer_id = None;
            }
            Ok(())
        })
    }

    /// Validates one upload the user confirmed, before any network call, and claims the upload slot.
    pub fn prepare_upload(
        &self,
        path: String,
        target: String,
        app_key: String,
        package: Option<String>,
        status: Option<String>,
    ) -> Result<UploadJob, String> {
        let (entry, settings) = {
            let s = self.lock();
            (s.entries.get(&path).cloned().ok_or("File tidak ada di katalog.")?, s.settings.clone())
        };
        if entry.missing || !Path::new(&path).is_file() {
            return Err("File tidak ditemukan.".into());
        }
        let package = clean(package);
        match target.as_str() {
            "play" if entry.format != "aab" => return Err("Play Console hanya menerima AAB untuk upload ini.".into()),
            "play" if settings.play_account.is_none() => return Err("Akun Play belum diatur.".into()),
            "play" if !package.as_deref().is_some_and(upload::valid_package) => return Err("Package ID tidak valid.".into()),
            "testflight" if entry.format != "ipa" => return Err("TestFlight hanya menerima IPA.".into()),
            "testflight" if settings.asc_key_id.is_none() => return Err("API key App Store Connect belum diatur.".into()),
            "play" | "testflight" => {}
            _ => return Err("Tujuan upload tidak dikenal.".into()),
        }
        if self.uploading.swap(true, Ordering::SeqCst) {
            return Err("Upload lain sedang berjalan.".into());
        }
        if let Some(p) = &package {
            let mut s = self.lock();
            s.settings.play_packages.insert(app_key, p.clone());
            let _ = self.save(&mut s);
        }
        let tmp_root = self.file.parent().map(|d| d.join("tmp")).unwrap_or_else(std::env::temp_dir);
        Ok(UploadJob { path, target, package, status, settings, tmp_root })
    }

    /// Blocking upload; records the outcome on the entry and releases the upload slot.
    pub fn run_upload(&self, job: UploadJob, mut progress: impl FnMut(u64, u64)) -> (bool, String) {
        let file = PathBuf::from(&job.path);
        let mut last = Instant::now() - Duration::from_secs(1);
        let result = if job.target == "play" {
            keychain(KC_PLAY).and_then(|k| k.get_password().map_err(|_| "Kredensial Play tidak ada di Keychain.".to_string())).and_then(|sa| {
                let status = job.status.as_deref().unwrap_or("completed");
                upload::play_upload(&upload::PLAY, &sa, job.package.as_deref().unwrap_or(""), &file, status, &mut |sent, total| {
                    if sent == total || last.elapsed() >= Duration::from_millis(100) {
                        last = Instant::now();
                        progress(sent, total);
                    }
                })
                .map(|vc| format!("versionCode {vc} dirilis ke track internal ({status})."))
            })
        } else {
            keychain(KC_ASC).and_then(|k| k.get_password().map_err(|_| "Kunci .p8 tidak ada di Keychain.".to_string())).and_then(|p8| {
                upload::testflight_upload(
                    Path::new("/usr/bin/xcrun"),
                    job.settings.asc_key_id.as_deref().unwrap_or(""),
                    job.settings.asc_issuer_id.as_deref().unwrap_or(""),
                    &p8,
                    &file,
                    &job.tmp_root,
                )
            })
        };
        let (ok, message) = match result {
            Ok(m) => (true, m),
            Err(e) => (false, e),
        };
        {
            let mut s = self.lock();
            if let Some(e) = s.entries.get_mut(&job.path) {
                e.uploads.push(UploadRecord { target: job.target.clone(), at: now(), ok, message: message.clone() });
            }
            let _ = self.save(&mut s);
        }
        self.uploading.store(false, Ordering::SeqCst);
        (ok, message)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settings(roots: &[&Path]) -> Settings {
        Settings { roots: roots.iter().map(|p| p.display().to_string()).collect(), ..Default::default() }
    }

    #[test]
    fn same_name_in_two_folders_and_missing_after_scan() {
        let d = tempfile::tempdir().unwrap();
        let (a, b) = (d.path().join("a"), d.path().join("b/deep"));
        fs::create_dir_all(&a).unwrap();
        fs::create_dir_all(&b).unwrap();
        let name = "abanggas-customer-20261209-132937-v3.3.1+107.apk";
        fs::write(a.join(name), b"PK1").unwrap();
        fs::write(b.join(name), b"PK22").unwrap();
        fs::write(a.join("readme.txt"), b"x").unwrap();
        fs::create_dir_all(d.path().join(".hidden")).unwrap();
        fs::write(d.path().join(".hidden/x.apk"), b"x").unwrap();

        let s = settings(&[d.path()]);
        let (entries, r, _) = scan(&s, &Tools::default(), &BTreeMap::new(), |_, _, _| {});
        assert_eq!(r.found, 2);
        assert_eq!(entries.len(), 2, "same file name in two folders stays two entries");
        assert!(entries.values().all(|e| e.meta.build.as_ref().unwrap().value == "107"));

        let mut entries = entries;
        let key = a.join(name).display().to_string();
        entries.get_mut(&key).unwrap().note = "Dikirim ke QA".into();
        fs::remove_file(a.join(name)).unwrap();
        let (entries, r, _) = scan(&s, &Tools::default(), &entries, |_, _, _| {});
        assert_eq!(r.missing, 1);
        let e = &entries[&key];
        assert!(e.missing, "vanished file is flagged, not dropped");
        assert_eq!(e.note, "Dikirim ke QA");

        // File comes back → no longer missing.
        fs::write(a.join(name), b"PK1").unwrap();
        let (entries, _, _) = scan(&s, &Tools::default(), &entries, |_, _, _| {});
        assert!(!entries[&key].missing);
    }

    #[test]
    fn symlinks_are_not_followed() {
        let d = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        fs::write(outside.path().join("o.apk"), b"x").unwrap();
        std::os::unix::fs::symlink(outside.path(), d.path().join("link")).unwrap();
        std::os::unix::fs::symlink(outside.path().join("o.apk"), d.path().join("o.apk")).unwrap();
        let (entries, _, _) = scan(&settings(&[d.path()]), &Tools::default(), &BTreeMap::new(), |_, _, _| {});
        assert!(entries.is_empty());
    }

    #[test]
    fn changed_file_is_reread_and_unchanged_is_kept() {
        let d = tempfile::tempdir().unwrap();
        let f = d.path().join("x-v1.0.0+1.ipa");
        fs::write(&f, b"bad").unwrap();
        let s = settings(&[d.path()]);
        let (e1, r1, _) = scan(&s, &Tools::default(), &BTreeMap::new(), |_, _, _| {});
        assert_eq!(r1.reread, 1);
        assert!(e1.values().next().unwrap().meta.issue.is_some(), "corrupt IPA reported, scan continues");
        fs::write(&f, b"badder").unwrap();
        let (e2, _, _) = scan(&s, &Tools::default(), &e1, |_, _, _| {});
        assert_eq!(e2.values().next().unwrap().size, 6);
    }

    /// Read-only check against real files: `OJAN_REAL_DIR=~/Desktop cargo test real_dir -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn real_dir() {
        let dir = std::env::var("OJAN_REAL_DIR").expect("set OJAN_REAL_DIR");
        let s = Settings { roots: vec![dir], ..Default::default() };
        let t0 = Instant::now();
        let (entries, r, icons) = scan(&s, &tools_for(&s), &BTreeMap::new(), |_, _, _| {});
        for e in entries.values() {
            let f = |x: &Option<meta::Field>| x.as_ref().map_or("-".into(), |f| format!("{} [{}]", f.value, f.source));
            let icon = e.icon.as_ref().map_or("tanpa ikon".into(), |k| format!("ikon {}B", icons[k].len()));
            println!("{:<52} {} | {} | {} | {icon} | {}", e.file_name, f(&e.meta.app_id), f(&e.meta.version), f(&e.meta.build), e.meta.issue.as_deref().unwrap_or("ok"));
        }
        println!("{} file, {} masalah, {:?}", r.found, r.problems.len(), t0.elapsed());
        if let Ok(out) = std::env::var("OJAN_DUMP") {
            let v = serde_json::json!({ "entries": entries.values().collect::<Vec<_>>(), "icons": icons });
            fs::write(out, serde_json::to_vec(&v).unwrap()).unwrap();
        }
    }

    #[test]
    fn missing_root_is_reported() {
        let s = Settings { roots: vec!["/nonexistent/ojanrelease".into()], ..Default::default() };
        let (_, r, _) = scan(&s, &Tools::default(), &BTreeMap::new(), |_, _, _| {});
        assert_eq!(r.problems.len(), 1);
    }
}

use semver::Version;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    collections::BTreeMap,
    env, fs,
    io::Read,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

#[derive(Debug, Deserialize, Serialize, Default, Clone)]
#[serde(default)]
pub struct ToolPaths {
    pub go: String,
    pub flutter: String,
    pub node: String,
    pub pod: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Readiness {
    pub tools: Vec<Tool>,
    pub ports: Vec<Port>,
    pub issues: Vec<String>,
    pub has_go: bool,
    pub has_flutter: bool,
    pub has_sonar: bool,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Tool {
    name: &'static str,
    requested: Option<String>,
    detected: Option<String>,
    path: Option<PathBuf>,
    source: Option<String>,
    status: Status,
    note: Option<String>,
}

#[derive(Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
enum Status {
    Match,
    Attention,
    Unverified,
}

#[derive(Debug, Serialize)]
pub struct Port {
    port: u16,
    status: &'static str,
    process: Option<String>,
}

#[derive(Deserialize)]
struct FlutterManifest {
    dependencies: Option<BTreeMap<String, serde_yaml_ng::Value>>,
    dev_dependencies: Option<BTreeMap<String, serde_yaml_ng::Value>>,
    environment: Option<BTreeMap<String, serde_yaml_ng::Value>>,
}

pub fn inspect(repo: &Path, paths: &ToolPaths, ports: &[u16]) -> Readiness {
    let mut report = Readiness {
        tools: Vec::new(),
        ports: check_ports(ports),
        issues: Vec::new(),
        has_go: false,
        has_flutter: false,
        has_sonar: false,
    };

    if let Some(manifest) = manifest(repo, "go.mod", &mut report.issues) {
        report.has_go = true;
        report.has_sonar = local_file(repo, "sonar-scan.sh").is_ok_and(|path| path.is_some());
        let minimum = directive(&manifest, "go");
        let preferred = directive(&manifest, "toolchain").filter(|value| *value != "default");
        let mut tool = probe("Go", "go", &paths.go, &["version"], |text| {
            text.split_whitespace()
                .nth(2)
                .and_then(|value| value.strip_prefix("go"))
                .map(str::to_owned)
        });
        tool.requested = match (minimum, preferred) {
            (Some(minimum), Some(preferred)) => Some(format!("{minimum} · {preferred}")),
            (Some(minimum), None) => Some(minimum.into()),
            (None, _) => {
                report
                    .issues
                    .push("go.mod tidak berisi direktif versi Go yang dapat diperiksa.".into());
                None
            }
        };
        tool.status = if let Some(required) = preferred.or(minimum) {
            version_status(tool.detected.as_deref(), required, matches_minimum)
        } else {
            Status::Unverified
        };
        report.tools.push(tool);
    }

    if let Some(contents) = manifest(repo, "pubspec.yaml", &mut report.issues) {
        match serde_yaml_ng::from_str::<FlutterManifest>(&contents) {
            Ok(pubspec) if declares_flutter(&pubspec) => {
                report.has_flutter = true;
                let environment = pubspec
                    .environment
                    .as_ref()
                    .and_then(|map| map.get("flutter"))
                    .and_then(serde_yaml_ng::Value::as_str);
                check_flutter(repo, paths, environment, &mut report);
            }
            Ok(_) => {}
            Err(_) => report
                .issues
                .push("pubspec.yaml tidak dapat diurai. Periksa sintaks YAML.".into()),
        }
    }

    if let Some(contents) = manifest(repo, "package.json", &mut report.issues) {
        let mut tool = probe("Node.js", "node", &paths.node, &["--version"], |text| {
            text.trim().strip_prefix('v').map(str::to_owned)
        });
        match serde_json::from_str::<Value>(&contents) {
            Ok(data) if data.is_object() => {
                tool.requested = data
                    .pointer("/engines/node")
                    .and_then(Value::as_str)
                    .map(str::to_owned);
                if let Some(required) = tool.requested.as_deref() {
                    tool.status =
                        version_status(tool.detected.as_deref(), required, matches_constraint);
                    if tool.status == Status::Unverified && tool.detected.is_some() {
                        tool.note =
                            Some("Rentang engines.node perlu dibandingkan secara manual.".into());
                    }
                }
            }
            _ => {
                tool.status = Status::Unverified;
                report
                    .issues
                    .push("package.json tidak dapat diurai sebagai objek JSON.".into());
            }
        }
        report.tools.push(tool);
    }
    report
}

fn local_file(repo: &Path, file: &str) -> Result<Option<PathBuf>, String> {
    let mut path = repo.to_owned();
    for component in Path::new(file).components() {
        path.push(component);
        match fs::symlink_metadata(&path) {
            Ok(info) if info.is_symlink() => {
                return Err(format!("{file} adalah symlink dan dilewati."))
            }
            Ok(_) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(format!("{file} tidak dapat diakses: {error}")),
        }
    }
    Ok(path.is_file().then_some(path))
}

fn bounded_read(path: &Path) -> Option<String> {
    const MAX_BYTES: usize = 4 * 1024 * 1024;
    let mut text = String::new();
    fs::File::open(path)
        .ok()?
        .take(MAX_BYTES as u64 + 1)
        .read_to_string(&mut text)
        .ok()?;
    (text.len() <= MAX_BYTES).then_some(text)
}

fn manifest(repo: &Path, file: &str, issues: &mut Vec<String>) -> Option<String> {
    match local_file(repo, file) {
        Ok(Some(path)) => bounded_read(&path).or_else(|| {
            issues.push(format!(
                "{file} tidak dapat dibaca sebagai teks UTF-8 hingga 4 MiB."
            ));
            None
        }),
        Ok(None) => None,
        Err(message) => {
            issues.push(message);
            None
        }
    }
}

fn directive<'a>(contents: &'a str, key: &str) -> Option<&'a str> {
    contents.lines().find_map(|line| {
        let mut parts = line.split_whitespace();
        (parts.next()? == key).then(|| parts.next()).flatten()
    })
}

fn declares_flutter(manifest: &FlutterManifest) -> bool {
    [&manifest.dependencies, &manifest.dev_dependencies]
        .into_iter()
        .flatten()
        .any(|deps| {
            deps.get("flutter")
                .and_then(|value| value.get("sdk"))
                .and_then(serde_yaml_ng::Value::as_str)
                == Some("flutter")
        })
}

fn check_flutter(
    repo: &Path,
    paths: &ToolPaths,
    environment: Option<&str>,
    report: &mut Readiness,
) {
    let fvm =
        manifest(repo, ".fvmrc", &mut report.issues).and_then(
            |contents| match serde_json::from_str::<Value>(&contents) {
                Ok(value) => value
                    .get("flutter")
                    .and_then(Value::as_str)
                    .map(str::to_owned),
                Err(_) => {
                    report
                        .issues
                        .push(".fvmrc tidak dapat diurai sebagai JSON.".into());
                    None
                }
            },
        );
    let local_sdk =
        manifest(repo, "android/local.properties", &mut report.issues).and_then(|contents| {
            contents.lines().find_map(|line| {
                let (key, value) = line.split_once('=')?;
                (key.trim() == "flutter.sdk" && !value.trim().is_empty())
                    .then(|| repo.join(value.trim().replace(r"\ ", " ").replace(r"\:", ":")))
            })
        });
    let mut sources = Vec::new();
    if let Some(version) = fvm.as_ref() {
        let link = repo.join(".fvm/flutter_sdk");
        let home_cache = env::var_os("HOME")
            .map(PathBuf::from)
            .map(|home| home.join("fvm/versions").join(version));
        let sdk = link
            .is_dir()
            .then_some(link)
            .or_else(|| home_cache.filter(|path| path.is_dir()));
        sources.push((".fvmrc", Some(version.as_str()), sdk));
    }
    if let Some(sdk) = local_sdk {
        sources.push(("android/local.properties", environment, Some(sdk)));
    }
    for (source, requested, sdk) in &sources {
        let mut tool = flutter_tool(
            "Flutter SDK proyek",
            sdk.as_ref().map(|path| path.join("bin/flutter")),
            *requested,
        );
        tool.source = Some((*source).into());
        report.tools.push(tool);
    }
    let requested = if sources.is_empty() {
        environment
    } else {
        None
    };
    report.tools.push(flutter_tool(
        "Flutter global",
        executable("flutter", &paths.flutter),
        requested,
    ));
    report
        .tools
        .push(probe("Xcode", "xcodebuild", "", &["-version"], |text| {
            text.lines()
                .next()
                .and_then(|line| line.strip_prefix("Xcode "))
                .map(str::to_owned)
        }));
    report.tools.push(probe(
        "CocoaPods",
        "pod",
        &paths.pod,
        &["--version"],
        |text| {
            text.lines()
                .find(|line| version(line.trim()).is_some())
                .map(|line| line.trim().into())
        },
    ));
}

fn flutter_tool(name: &'static str, path: Option<PathBuf>, requested: Option<&str>) -> Tool {
    let detected = path
        .as_deref()
        .filter(|path| is_executable(path))
        .and_then(flutter_version);
    let mut tool = tool_result(name, path, detected);
    tool.requested = requested.map(str::to_owned);
    if let Some(required) = requested {
        tool.status = version_status(tool.detected.as_deref(), required, matches_constraint);
    }
    if tool.detected.is_none() && tool.path.as_deref().is_some_and(is_executable) {
        tool.note = Some("Metadata versi SDK lokal tidak tersedia.".into());
    }
    tool
}

fn flutter_version(executable: &Path) -> Option<String> {
    let resolved = fs::canonicalize(executable).ok()?;
    let sdk = resolved.parent()?.parent()?;
    let cached = local_file(sdk, "bin/cache/flutter.version.json")
        .ok()
        .flatten()
        .and_then(|path| bounded_read(&path))
        .and_then(|text| serde_json::from_str::<Value>(&text).ok())
        .and_then(|value| value.get("frameworkVersion")?.as_str().map(str::to_owned));
    cached
        .or_else(|| {
            local_file(sdk, "version")
                .ok()
                .flatten()
                .and_then(|path| bounded_read(&path))
                .map(|value| value.trim().into())
        })
        .filter(|value| !value.is_empty())
}

fn tool_result(name: &'static str, path: Option<PathBuf>, detected: Option<String>) -> Tool {
    let status = if detected.is_some() {
        Status::Match
    } else {
        Status::Unverified
    };
    let note = if path.is_none() {
        Some("Executable tidak ditemukan. Periksa lokasi di Pengaturan.".into())
    } else if detected.is_none() {
        Some(
            "Path tersedia, tetapi versi tidak dapat dibaca. Periksa executable dan izinnya."
                .into(),
        )
    } else {
        None
    };
    Tool {
        name,
        requested: None,
        detected,
        path,
        source: None,
        status,
        note,
    }
}

fn probe(
    label: &'static str,
    command: &str,
    manual: &str,
    args: &[&str],
    parse: impl FnOnce(&str) -> Option<String>,
) -> Tool {
    let path = executable(command, manual);
    let detected = path
        .as_deref()
        .filter(|path| is_executable(path))
        .and_then(|path| run_tool(path, args))
        .and_then(|output| parse(&output));
    tool_result(label, path, detected)
}

fn is_executable(path: &Path) -> bool {
    path.metadata()
        .is_ok_and(|info| info.is_file() && info.permissions().mode() & 0o111 != 0)
}

fn executable(command: &str, manual: &str) -> Option<PathBuf> {
    if !manual.is_empty() {
        return Some(PathBuf::from(manual));
    }
    let terminal = env::var_os("PATH").unwrap_or_default();
    let home = env::var_os("HOME").map(PathBuf::from);
    let defaults = ["/opt/homebrew/bin", "/usr/local/bin", "/usr/bin"].map(PathBuf::from);
    let personal = home.into_iter().flat_map(|home| {
        [
            home.join(".local/bin"),
            home.join("fvm/default/bin"),
            home.join("flutter/bin"),
            home.join("development/flutter/bin"),
            home.join("Program Files/flutter/bin"),
        ]
    });
    env::split_paths(&terminal)
        .chain(defaults)
        .chain(personal)
        .filter(|directory| directory.is_absolute())
        .map(|directory| directory.join(command))
        .find(|file| is_executable(file))
}

fn run_tool(path: &Path, args: &[&str]) -> Option<String> {
    let mut process = Command::new(path);
    process
        .env_clear()
        .current_dir("/var/empty")
        .args(args)
        .env(
            "PATH",
            "/opt/homebrew/bin:/usr/local/bin:/usr/bin:/bin:/usr/sbin",
        )
        .env("LANG", "C")
        .env("GOTOOLCHAIN", "local")
        .env("GOENV", "off")
        .env("GOPROXY", "off")
        .env("GOSUMDB", "off")
        .env("COCOAPODS_DISABLE_STATS", "true")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    if let Some(home) = env::var_os("HOME") {
        process.env("HOME", home);
    }
    let mut child = process.spawn().ok()?;
    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) if status.success() => {
                let mut text = String::new();
                child
                    .stdout
                    .take()?
                    .take(1024 * 1024)
                    .read_to_string(&mut text)
                    .ok()?;
                return Some(text);
            }
            Ok(Some(_)) => return None,
            Ok(None) if start.elapsed() < Duration::from_secs(4) => {
                thread::sleep(Duration::from_millis(25))
            }
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    }
}

fn version(text: &str) -> Option<Version> {
    let text = text.trim().trim_start_matches("go").trim_start_matches('v');
    Version::parse(text).ok().or_else(|| {
        (text.split('.').count() == 2)
            .then(|| Version::parse(&format!("{text}.0")).ok())
            .flatten()
    })
}

fn matches_minimum(installed: &Version, required: &str) -> Option<bool> {
    Some(installed >= &version(required)?)
}

fn matches_constraint(installed: &Version, required: &str) -> Option<bool> {
    if let Ok(exact) = Version::parse(required.trim().trim_start_matches('v')) {
        return Some(installed == &exact);
    }
    // Dart and Node accept whitespace-separated comparisons. Cargo semver expects commas.
    for alternative in required.split("||") {
        let parse = semver::VersionReq::parse(alternative.trim()).or_else(|_| {
            let normalized = alternative
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(", ");
            semver::VersionReq::parse(&normalized)
        });
        let range = parse.ok()?;
        if range.matches(installed) {
            return Some(true);
        }
    }
    Some(false)
}

fn version_status(
    installed: Option<&str>,
    required: &str,
    compare: impl FnOnce(&Version, &str) -> Option<bool>,
) -> Status {
    match installed
        .and_then(version)
        .and_then(|installed| compare(&installed, required))
    {
        Some(true) => Status::Match,
        Some(false) => Status::Attention,
        None => Status::Unverified,
    }
}

fn check_ports(ports: &[u16]) -> Vec<Port> {
    if ports.is_empty() {
        return Vec::new();
    }
    let listeners = Command::new("/usr/sbin/netstat")
        .args(["-an", "-p", "tcp"])
        .output()
        .ok()
        .filter(|output| output.status.success() && output.stderr.is_empty())
        .map(|output| String::from_utf8_lossy(&output.stdout).into_owned());
    ports.iter().map(|port| {
        let selector = format!("-iTCP:{port}");
        let process = Command::new("/usr/sbin/lsof").args(["-nP", "-a", &selector, "-sTCP:LISTEN", "-Fc"])
            .output().ok().and_then(|output| {
                let names = String::from_utf8_lossy(&output.stdout);
                let names: std::collections::BTreeSet<_> = names.lines().filter_map(|line| line.strip_prefix('c')).collect();
                (!names.is_empty()).then(|| names.into_iter().collect::<Vec<_>>().join(", "))
            });
        let listening = listeners.as_deref().map(|output| output.lines().any(|line| {
            let parts: Vec<_> = line.split_whitespace().collect();
            matches!(parts.as_slice(), [protocol, _, _, local, _, "LISTEN", ..]
                if protocol.starts_with("tcp") && local.rsplit('.').next().and_then(|value| value.parse::<u16>().ok()) == Some(*port))
        }));
        let status = match (process.is_some(), listening) {
            (true, _) | (_, Some(true)) => "used",
            (_, Some(false)) => "free",
            _ => "unknown",
        };
        Port { port: *port, status, process }
    }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "requires local Go + Sonar and Flutter checkouts"]
    fn scans_local_projects_without_changing_git_indexes() {
        for (variable, is_go) in [("OJAN_SMOKE_GO", true), ("OJAN_SMOKE_FLUTTER", false)] {
            let path =
                fs::canonicalize(env::var_os(variable).expect("set the checkout path")).unwrap();
            let index = path.join(".git/index");
            let before = fs::read(&index).unwrap();
            let scan = crate::repos::scan(&path).unwrap();
            assert!(scan.checkouts.iter().any(|checkout| checkout.path == path));
            let report = inspect(&path, &ToolPaths::default(), &[]);
            if is_go {
                assert!(report.has_go && report.has_sonar);
                assert!(report.tools.iter().any(|tool| tool.name == "Go"));
            } else {
                assert!(report.has_flutter);
                assert!(report
                    .tools
                    .iter()
                    .any(|tool| tool.name == "Flutter global"));
                assert!(report
                    .tools
                    .iter()
                    .any(|tool| tool.name == "Flutter SDK proyek"));
            }
            assert_eq!(fs::read(index).unwrap(), before);
        }
    }

    #[test]
    fn detects_manifest_errors_and_missing_toolchain() {
        let fixture = tempfile::tempdir().unwrap();
        let root = fixture.path();
        fs::write(root.join("go.mod"), "module sample\n\ngo 1.24.3\n").unwrap();
        fs::write(root.join("sonar-scan.sh"), "exit 1\n").unwrap();
        fs::write(root.join("package.json"), "{ broken").unwrap();
        fs::write(root.join("pubspec.yaml"), "dependencies: [").unwrap();
        let missing = root.join("unavailable").to_string_lossy().into_owned();
        let report = inspect(
            root,
            &ToolPaths {
                go: missing.clone(),
                node: missing,
                ..Default::default()
            },
            &[],
        );
        assert!(report.has_go);
        assert!(report.has_sonar);
        assert!(!report.has_flutter);
        assert_eq!(report.issues.len(), 2);
        assert_eq!(report.tools[0].requested.as_deref(), Some("1.24.3"));
        assert_eq!(report.tools[0].status, Status::Unverified);
        assert!(report.tools[0].detected.is_none());
    }

    #[test]
    fn distinguishes_flutter_project_sdk_and_global_version() {
        let fixture = tempfile::tempdir().unwrap();
        let root = fixture.path();
        let sdk = root.join("sdk");
        fs::create_dir_all(sdk.join("bin/cache")).unwrap();
        fs::create_dir(root.join("android")).unwrap();
        fs::write(
            root.join("android/local.properties"),
            format!("flutter.sdk={}\nsdk.dir=/android\n", sdk.display()),
        )
        .unwrap();
        fs::write(root.join(".fvmrc"), r#"{"flutter":"3.38.5"}"#).unwrap();
        fs::write(
            root.join("pubspec.yaml"),
            "dependencies: {flutter: {sdk: flutter}}\nenvironment: {flutter: '>=3.30.0 <4.0.0'}\n",
        )
        .unwrap();
        fs::write(
            sdk.join("bin/cache/flutter.version.json"),
            r#"{"frameworkVersion":"3.38.5"}"#,
        )
        .unwrap();
        let flutter = sdk.join("bin/flutter");
        fs::write(&flutter, "#!/bin/sh\nexit 2\n").unwrap();
        fs::set_permissions(&flutter, fs::Permissions::from_mode(0o755)).unwrap();
        let report = inspect(
            root,
            &ToolPaths {
                flutter: flutter.to_string_lossy().into_owned(),
                pod: "/missing/pod".into(),
                ..Default::default()
            },
            &[],
        );
        assert!(report.has_flutter);
        assert_eq!(report.tools[0].source.as_deref(), Some(".fvmrc"));
        assert_eq!(
            report.tools[1].source.as_deref(),
            Some("android/local.properties")
        );
        assert_eq!(report.tools[1].status, Status::Match);
        assert_eq!(report.tools[2].name, "Flutter global");
        assert_eq!(report.tools[2].detected.as_deref(), Some("3.38.5"));
    }
}

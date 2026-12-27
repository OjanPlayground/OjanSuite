//! Shared by the menu bar sampler and the Resources view.
mod metrics;
use serde_json::{json, Value};
use std::{
    fs, io,
    io::Write,
    os::unix::fs::OpenOptionsExt,
    path::{Path, PathBuf},
    process::Command,
    time::{SystemTime, UNIX_EPOCH},
};

fn home() -> PathBuf {
    PathBuf::from(std::env::var_os("HOME").expect("HOME"))
}
pub fn root() -> PathBuf {
    home().join("Library/Application Support/com.ojan.ojansuite/resources")
}
fn colima() -> PathBuf {
    home().join("Library/Application Support/ColimaScaler")
}
fn gradle() -> PathBuf {
    home().join(".gradle/gradle.properties")
}
fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}
fn read(path: PathBuf) -> Value {
    fs::read(path)
        .ok()
        .and_then(|s| serde_json::from_slice(&s).ok())
        .unwrap_or(Value::Null)
}
fn write(path: &Path, data: &[u8]) -> io::Result<()> {
    let tmp = path.with_extension(format!("{}.tmp", std::process::id()));
    let mut f = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&tmp)?;
    f.write_all(data)?;
    fs::rename(tmp, path)
}
fn locked() -> io::Result<fs::File> {
    fs::create_dir_all(root())?;
    let f = fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(root().join("lock"))?;
    f.lock()?;
    Ok(f)
}
const MANAGED: &str = "# OjanSuite Resources\norg.gradle.daemon.idletimeout=900000\n";
fn change_gradle(old: &str, on: bool) -> io::Result<String> {
    let base = old.replace(MANAGED, "");
    if on
        && base
            .lines()
            .any(|s| s.trim_start().starts_with("org.gradle.daemon.idletimeout"))
    {
        return Err(io::Error::other(
            "Timeout Gradle sudah diatur secara manual",
        ));
    }
    if on {
        Ok(format!("{MANAGED}{base}"))
    } else {
        Ok(base)
    }
}
fn toggle(path: &Path, on: bool) -> io::Result<()> {
    if on {
        write(path, b"1\n")
    } else {
        match fs::remove_file(path) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
            res => res,
        }
    }
}
pub fn configure(key: &str, enabled: bool) -> io::Result<Value> {
    let _lock = locked()?;
    match key {
        "colima" if colima().join("scaler.py").exists() => {
            if colima().join("pending.json").exists() {
                return Err(io::Error::other("Tunggu restart Colima selesai"));
            }
            toggle(&colima().join("monitor-only"), !enabled)?;
        }
        "gradle" => {
            let file = gradle();
            if file.is_symlink() {
                return Err(io::Error::other("gradle.properties memakai symlink"));
            }
            fs::create_dir_all(file.parent().unwrap())?;
            let old = match fs::read_to_string(&file) {
                Err(e) if e.kind() == io::ErrorKind::NotFound => String::new(),
                r => r?,
            };
            let new = change_gradle(&old, enabled)?;
            if old != new {
                write(&file, new.as_bytes())?
            }
        }
        "simulator" => toggle(&root().join("simulator-enabled"), enabled)?,
        _ => return Err(io::Error::other("Aturan tidak tersedia")),
    }
    event(&format!(
        "{} {}",
        key,
        if enabled { "aktif" } else { "nonaktif" }
    ))?;
    Ok(status())
}
fn event(note: &str) -> io::Result<()> {
    let file = root().join("events.json");
    let mut events = read(file.clone()).as_array().cloned().unwrap_or_default();
    events.insert(0, json!({"at":now(),"note":note}));
    events.truncate(40);
    write(&file, json!(events).to_string().as_bytes())
}
pub fn status() -> Value {
    let state = read(colima().join("state.json"));
    let events = fs::read_to_string(colima().join("events.log")).unwrap_or_default();
    let colima_log: Vec<_> = events
        .lines()
        .rev()
        .filter(|l| {
            l.contains("Resizing ") || l.contains(" GiB ready") || l.contains("Restoring previous")
        })
        .take(6)
        .collect();
    let g = fs::read_to_string(gradle()).unwrap_or_default();
    let mut data = read(root().join("status.json"));
    if !data.is_object() {
        data = json!({})
    }
    data["rules"] = json!({"colima":colima().join("scaler.py").is_file() && !colima().join("monitor-only").exists(),
        "gradle":g.contains(MANAGED),"simulator":root().join("simulator-enabled").exists()});
    data["colima"] = json!({"state":state,"events":colima_log,"installed":colima().join("scaler.py").exists(),"pending":colima().join("pending.json").exists()});
    data["events"] = read(root().join("events.json"));
    data
}

#[link(name = "CoreGraphics", kind = "framework")]
extern "C" {
    fn CGEventSourceSecondsSinceLastEventType(state: i32, event: u32) -> f64;
}
fn idle() -> bool {
    let seconds = unsafe { CGEventSourceSecondsSinceLastEventType(0, u32::MAX) };
    seconds.is_finite() && (1800.0..86400.0 * 30.0).contains(&seconds)
}
fn dev_active() -> bool {
    // Conservatively skip shutdown when any IDE, runner, test or debugger is present.
    let Ok(out) = Command::new("/bin/ps").args(["-axo", "comm="]).output() else {
        return true;
    };
    !out.status.success()
        || out.stdout.is_empty()
        || String::from_utf8_lossy(&out.stdout).lines().any(|line| {
            let path = line.to_lowercase();
            [
                "simulator.app/",
                "xcode.app/contents/macos/",
                "visual studio code.app/",
                "android studio.app/",
                "/flutter",
                "/dart",
                "/lldb",
                "/debugserver",
                "/runner.app/",
                "/xcodebuild",
                "/xctest",
                "/devicectl",
                "/appium",
                "/maestro",
                "/cursor.app/",
                "/antigravity.app/",
            ]
            .iter()
            .any(|p| path.contains(p))
        })
}
fn sim_idle() -> io::Result<()> {
    if !idle() || dev_active() {
        return Ok(());
    }
    let out = Command::new("/usr/bin/xcrun")
        .args(["simctl", "list", "devices", "booted", "-j"])
        .output()?;
    if !out.status.success() {
        return Err(io::Error::other("simctl tidak tersedia"));
    }
    let dev: Value = serde_json::from_slice(&out.stdout)?;
    for (runtime, devices) in dev["devices"].as_object().into_iter().flatten() {
        if !runtime.contains(".iOS-") {
            continue;
        }
        for d in devices.as_array().into_iter().flatten() {
            let Some(id) = d["udid"].as_str() else {
                continue;
            };
            if id.len() != 36
                || !id.bytes().all(|c| c.is_ascii_hexdigit() || c == b'-')
                || d["state"] != "Booted"
            {
                continue;
            }
            if !idle() || dev_active() || !root().join("simulator-enabled").exists() {
                return Ok(());
            }
            if Command::new("/usr/bin/xcrun")
                .args(["simctl", "shutdown", id])
                .output()?
                .status
                .success()
            {
                event("Simulator iOS dihentikan setelah Mac tidak aktif 30 menit")?;
            } else {
                event("Simulator iOS gagal dihentikan")?
            }
        }
    }
    Ok(())
}
pub fn sample(background: bool) -> io::Result<Value> {
    let _lock = locked()?;
    let path = root().join("status.json");
    let prev = read(path.clone());
    let mut next = metrics::sample()?;
    let mut history = prev["history"].as_array().cloned().unwrap_or_default();
    let at = now();
    history.retain(|p| at.saturating_sub(p["at"].as_u64().unwrap_or_default()) < 3600);
    if history
        .last()
        .is_some_and(|p| p["at"].as_u64().unwrap_or(0) / 60 == at / 60)
    {
        history.pop();
    }
    history.push(json!({"at":at,"cpu":next["cpu"],"used":next["used"],"swap":next["swap"]}));
    next["history"] = json!(history);
    next["heartbeat"] = if background {
        json!(at)
    } else {
        prev["heartbeat"].clone()
    };
    write(&path, next.to_string().as_bytes())?;
    if background && root().join("simulator-enabled").exists() && sim_idle().is_err() {
        event("Pemeriksaan simulator gagal")?
    }
    Ok(status())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn preserves_gradle() {
        let old = "org.gradle.jvmargs=-Xmx1g\n";
        let on = change_gradle(old, true).unwrap();
        assert_eq!(change_gradle(&on, true).unwrap(), on);
        assert_eq!(change_gradle(&on, false).unwrap(), old);
        assert!(change_gradle("org.gradle.daemon.idletimeout=5000", true).is_err());
    }
}

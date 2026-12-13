pub mod readiness;
pub mod repos;

use readiness::{Readiness, ToolPaths};
use repos::Scan;
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs,
    io::Write,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::Mutex,
};

#[derive(Clone, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Settings {
    pub root: Option<PathBuf>,
    pub tool_paths: ToolPaths,
    pub ports: BTreeMap<PathBuf, Vec<u16>>,
    pub go_checklist: Vec<String>,
    pub flutter_checklist: Vec<String>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            root: None,
            tool_paths: ToolPaths::default(),
            ports: BTreeMap::new(),
            go_checklist: vec!["go test ./...".into()],
            flutter_checklist: vec!["flutter analyze".into(), "flutter test".into()],
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Startup {
    settings: Settings,
    suggested_root: Option<PathBuf>,
    warning: Option<String>,
}

pub struct Session {
    pub settings: Settings,
    pub checkouts: BTreeMap<PathBuf, PathBuf>,
}

pub struct Workspace {
    file: PathBuf,
    suggested_root: Option<PathBuf>,
    warning: Option<String>,
    session: Mutex<Session>,
}

impl Workspace {
    pub fn open(file: PathBuf, suggested_root: Option<PathBuf>) -> Self {
        let (settings, warning) = match fs::read(&file) {
            Ok(contents) => match serde_json::from_slice(&contents) {
                Ok(settings) => (settings, None),
                Err(_) => (
                    Settings::default(),
                    Some(
                        "Pengaturan tersimpan rusak. Pilih folder untuk memulai pengaturan baru."
                            .into(),
                    ),
                ),
            },
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                (Settings::default(), None)
            }
            Err(error) => (
                Settings::default(),
                Some(format!("Pengaturan tidak dapat dibaca: {error}")),
            ),
        };
        Self {
            file,
            suggested_root,
            warning,
            session: Mutex::new(Session {
                settings,
                checkouts: BTreeMap::new(),
            }),
        }
    }

    pub fn session(&self) -> Result<std::sync::MutexGuard<'_, Session>, String> {
        self.session
            .lock()
            .map_err(|_| "Sesi aplikasi bermasalah. Buka ulang OjanSuite.".into())
    }

    pub fn update(
        &self,
        change: impl FnOnce(&mut Settings, &BTreeMap<PathBuf, PathBuf>) -> Result<(), String>,
    ) -> Result<Settings, String> {
        let mut session = self.session()?;
        let mut settings = session.settings.clone();
        change(&mut settings, &session.checkouts)?;
        write_settings(&self.file, &settings)
            .map_err(|error| format!("Pengaturan gagal disimpan: {error}"))?;
        if settings.root != session.settings.root {
            session.checkouts.clear();
        }
        session.settings = settings.clone();
        Ok(settings)
    }

    pub fn tools_for_checkout(&self, path: &Path) -> Result<(ToolPaths, Vec<u16>), String> {
        let session = self.session()?;
        let group = session
            .checkouts
            .get(path)
            .ok_or("Checkout tidak ada dalam hasil pemindaian terbaru.")?;
        let canonical = fs::canonicalize(path)
            .map_err(|_| "Checkout sudah tidak tersedia. Pindai ulang folder.")?;
        if canonical != path {
            return Err("Lokasi checkout berubah. Pindai ulang folder.".into());
        }
        Ok((
            session.settings.tool_paths.clone(),
            session
                .settings
                .ports
                .get(group)
                .cloned()
                .unwrap_or_default(),
        ))
    }
}

fn write_settings(file: &Path, settings: &Settings) -> std::io::Result<()> {
    let directory = file.parent().expect("settings file has parent");
    fs::create_dir_all(directory)?;
    let mut stream = tempfile::NamedTempFile::new_in(directory)?;
    serde_json::to_writer_pretty(&mut stream, settings)?;
    stream.write_all(b"\n")?;
    stream.as_file().sync_all()?;
    stream.persist(file)?;
    Ok(())
}

impl Workspace {
    pub fn startup(&self) -> Result<Startup, String> {
        Ok(Startup {
            settings: self.session()?.settings.clone(),
            suggested_root: self.suggested_root.clone(),
            warning: self.warning.clone(),
        })
    }

    /// Folder the picker should open at: the saved root, else the suggested one.
    pub fn picker_start(&self) -> Option<PathBuf> {
        self.session()
            .ok()
            .and_then(|s| s.settings.root.clone())
            .or_else(|| self.suggested_root.clone())
            .filter(|p| p.is_dir())
    }

    /// Accepts an absolute path or one starting with `~/`.
    pub fn choose_root_path(&self, home: &Path, path: &str) -> Result<Settings, String> {
        let path = match path.strip_prefix("~/") {
            Some(relative) => home.join(relative),
            None => PathBuf::from(path),
        };
        self.store_root(path)
    }

    pub fn store_root(&self, path: PathBuf) -> Result<Settings, String> {
        if !path.is_absolute() {
            return Err("Masukkan path absolut atau mulai dengan ~/.".into());
        }
        let root = fs::canonicalize(path)
            .map_err(|error| format!("Folder tidak dapat dibuka: {error}"))?;
        if !root.is_dir() {
            return Err("Pilih sebuah folder.".into());
        }
        self.update(|settings, _| {
            settings.root = Some(root);
            Ok(())
        })
    }

    pub fn scan_repositories(&self) -> Result<Scan, String> {
        let root = self
            .session()?
            .settings
            .root
            .clone()
            .ok_or("Pilih folder sebelum memindai.")?;
        if fs::canonicalize(&root).ok().as_ref() != Some(&root) {
            return Err(
                "Lokasi folder berubah atau tidak dapat diakses. Pilih folder kembali.".into(),
            );
        }
        let scan = repos::scan(&root)?;
        let mut session = self.session()?;
        if session.settings.root.as_ref() != Some(&root) {
            return Err("Folder berubah saat pemindaian. Pindai ulang folder yang dipilih.".into());
        }
        session.checkouts = scan
            .checkouts
            .iter()
            .map(|checkout| (checkout.path.clone(), checkout.group.clone()))
            .collect();
        Ok(scan)
    }

    pub fn checkout_readiness(&self, path: &Path) -> Result<Readiness, String> {
        let (tools, ports) = self.tools_for_checkout(path)?;
        Ok(readiness::inspect(path, &tools, &ports))
    }

    pub fn save_preferences(
        &self,
        tool_paths: ToolPaths,
        go_checklist: Vec<String>,
        flutter_checklist: Vec<String>,
    ) -> Result<Settings, String> {
        for value in [
            &tool_paths.go,
            &tool_paths.flutter,
            &tool_paths.node,
            &tool_paths.pod,
        ] {
            if !value.is_empty() && (!Path::new(value).is_absolute() || value.contains('\0')) {
                return Err(
                    "Gunakan path absolut untuk executable, misalnya /opt/homebrew/bin/go.".into(),
                );
            }
        }
        self.update(|settings, _| {
            settings.tool_paths = tool_paths;
            settings.go_checklist = go_checklist;
            settings.flutter_checklist = flutter_checklist;
            Ok(())
        })
    }

    pub fn save_ports(&self, path: PathBuf, mut ports: Vec<u16>) -> Result<Settings, String> {
        if ports.contains(&0) || ports.len() > 64 {
            return Err("Masukkan hingga 64 port TCP dalam rentang 1–65535.".into());
        }
        ports.sort_unstable();
        ports.dedup();
        self.update(|settings, checkouts| {
            let group = checkouts
                .get(&path)
                .ok_or("Checkout tidak ada dalam hasil pemindaian terbaru.")?;
            if ports.is_empty() {
                settings.ports.remove(group);
            } else {
                settings.ports.insert(group.clone(), ports);
            }
            Ok(())
        })
    }

    /// Only checkouts from the latest scan can be opened.
    pub fn open_in_finder(&self, path: &Path) -> Result<(), String> {
        self.tools_for_checkout(path)?;
        let status = Command::new("/usr/bin/open")
            .args(["-a", "Finder"])
            .arg(path)
            .status()
            .map_err(|error| format!("Finder gagal dibuka: {error}"))?;
        status
            .success()
            .then_some(())
            .ok_or_else(|| "Finder gagal membuka checkout.".into())
    }

    /// Opens a scanned checkout in the chosen editor app (`open -a <app>`).
    pub fn open_in_editor(&self, path: &Path, app: &str) -> Result<(), String> {
        self.tools_for_checkout(path)?;
        const EDITORS: &[&str] = &["Visual Studio Code", "Zed", "Cursor", "Xcode"];
        if !EDITORS.contains(&app) {
            return Err("Editor tidak dikenal.".into());
        }
        let status = Command::new("/usr/bin/open")
            .args(["-a", app])
            .arg(path)
            .status()
            .map_err(|error| format!("{app} gagal dibuka: {error}"))?;
        status
            .success()
            .then_some(())
            .ok_or_else(|| format!("{app} tidak terpasang atau gagal membuka checkout."))
    }
}

/// Copies text to the macOS clipboard via pbcopy.
pub fn copy_text(text: &str) -> Result<(), String> {
    let mut child = Command::new("/usr/bin/pbcopy")
        .env("LANG", "en_US.UTF-8")
        .stdin(Stdio::piped())
        .spawn()
        .map_err(|error| error.to_string())?;
    let result = child
        .stdin
        .take()
        .ok_or("Clipboard tidak tersedia.")?
        .write_all(text.as_bytes());
    let status = child.wait().map_err(|error| error.to_string())?;
    result.map_err(|error| error.to_string())?;
    status
        .success()
        .then_some(())
        .ok_or_else(|| "Teks gagal disalin ke clipboard.".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saves_reloadable_settings_and_clears_stale_checkouts_on_root_change() {
        let fixture = tempfile::tempdir().unwrap();
        let file = fixture.path().join("data/settings.json");
        let workspace = Workspace::open(file.clone(), None);
        let previous = fixture.path().join("previous");
        workspace
            .session()
            .unwrap()
            .checkouts
            .insert(previous.clone(), previous);
        workspace
            .update(|settings, _| {
                settings.root = Some(fixture.path().to_owned());
                settings.ports.insert(fixture.path().to_owned(), vec![8080]);
                settings.go_checklist = vec!["go vet ./...".into()];
                Ok(())
            })
            .unwrap();
        assert!(workspace.session().unwrap().checkouts.is_empty());
        let reopened = Workspace::open(file, None);
        let reopened = reopened.session().unwrap();
        assert_eq!(
            reopened.settings.ports.get(fixture.path()),
            Some(&vec![8080])
        );
        assert_eq!(reopened.settings.go_checklist, ["go vet ./..."]);
        assert_eq!(reopened.settings.root.as_deref(), Some(fixture.path()));
    }
}

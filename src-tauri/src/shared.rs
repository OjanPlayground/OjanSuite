//! Utilities every module used to duplicate (`shared_*`).
use serde_json::Value;
use std::fs;
use std::path::PathBuf;
use std::process::Command;
use tauri::{AppHandle, Manager};

#[tauri::command]
pub fn shared_reveal_in_finder(path: PathBuf) -> Result<(), String> {
    Command::new("/usr/bin/open")
        .arg("-R")
        .arg(&path)
        .spawn()
        .map_err(|e| format!("Gagal membuka Finder: {}", e))?;
    Ok(())
}

#[tauri::command]
pub fn shared_open_fda_settings() -> Result<(), String> {
    open_settings_pane("x-apple.systempreferences:com.apple.preference.security?Privacy_AllFiles")
}

/// Only the System Settings panes onboarding needs; never an arbitrary URL.
#[tauri::command]
pub fn shared_open_system_settings(pane: String) -> Result<(), String> {
    let url = match pane.as_str() {
        "fda" => "x-apple.systempreferences:com.apple.preference.security?Privacy_AllFiles",
        "notifications" => "x-apple.systempreferences:com.apple.Notifications-Settings.extension",
        "login" => "x-apple.systempreferences:com.apple.LoginItems-Settings.extension",
        "firewall" => "x-apple.systempreferences:com.apple.Network-Settings.extension?Firewall",
        _ => return Err("Panel pengaturan tidak dikenal.".into()),
    };
    open_settings_pane(url)
}

fn open_settings_pane(url: &str) -> Result<(), String> {
    Command::new("/usr/bin/open")
        .arg(url)
        .spawn()
        .map_err(|e| format!("Gagal membuka System Settings: {}", e))?;
    Ok(())
}

#[tauri::command]
pub async fn shared_copy_text(text: String) -> Result<(), String> {
    tokio::task::spawn_blocking(move || workspace_core::copy_text(&text))
        .await
        .map_err(|e| e.to_string())?
}

fn prefs_file(app: &AppHandle) -> Result<PathBuf, String> {
    Ok(app.path().app_data_dir().map_err(|e| e.to_string())?.join("preferences.json"))
}

/// App preferences (onboarding done, editor, toggles) as one JSON object.
#[tauri::command]
pub fn shared_get_prefs(app: AppHandle) -> Result<(Value, String), String> {
    let file = prefs_file(&app)?;
    let value = fs::read(&file)
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or(Value::Object(Default::default()));
    let dir = file.parent().map(|d| d.display().to_string()).unwrap_or_default();
    Ok((value, dir))
}

#[tauri::command]
pub fn shared_set_prefs(app: AppHandle, prefs: Value) -> Result<(), String> {
    if !prefs.is_object() {
        return Err("Preferensi harus berupa objek.".into());
    }
    let file = prefs_file(&app)?;
    if let Some(dir) = file.parent() {
        fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let tmp = file.with_extension("json.tmp");
    let data = serde_json::to_vec_pretty(&prefs).map_err(|e| e.to_string())?;
    fs::write(&tmp, data)
        .and_then(|_| fs::rename(&tmp, &file))
        .map_err(|e| format!("Gagal menyimpan preferensi: {e}"))
}

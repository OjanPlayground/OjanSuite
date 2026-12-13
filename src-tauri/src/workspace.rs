//! Workspace IPC (`workspace_*`), ported from OjanWorkspace. Git and readiness logic live in workspace-core.
use std::path::PathBuf;
use tauri::{AppHandle, Manager, State};
use workspace_core::readiness::{Readiness, ToolPaths};
use workspace_core::repos::Scan;
use workspace_core::{Settings, Startup, Workspace};

pub struct WorkspaceState(pub Workspace);

#[tauri::command]
pub fn workspace_startup(state: State<'_, WorkspaceState>) -> Result<Startup, String> {
    state.0.startup()
}

/// Accepts an absolute path or `~/…` (from the folder picker or typed by the user).
#[tauri::command]
pub fn workspace_choose_root_path(app: AppHandle, state: State<'_, WorkspaceState>, path: String) -> Result<Settings, String> {
    let home = app.path().home_dir().map_err(|e| e.to_string())?;
    state.0.choose_root_path(&home, &path)
}

#[tauri::command]
pub async fn workspace_scan_repositories(app: AppHandle) -> Result<Scan, String> {
    tauri::async_runtime::spawn_blocking(move || app.state::<WorkspaceState>().0.scan_repositories())
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn workspace_checkout_readiness(app: AppHandle, path: PathBuf) -> Result<Readiness, String> {
    tauri::async_runtime::spawn_blocking(move || app.state::<WorkspaceState>().0.checkout_readiness(&path))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
pub fn workspace_save_preferences(
    state: State<'_, WorkspaceState>,
    tool_paths: ToolPaths,
    go_checklist: Vec<String>,
    flutter_checklist: Vec<String>,
) -> Result<Settings, String> {
    state.0.save_preferences(tool_paths, go_checklist, flutter_checklist)
}

#[tauri::command]
pub fn workspace_save_ports(state: State<'_, WorkspaceState>, path: PathBuf, ports: Vec<u16>) -> Result<Settings, String> {
    state.0.save_ports(path, ports)
}

#[tauri::command]
pub async fn workspace_open_in_finder(app: AppHandle, path: PathBuf) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || app.state::<WorkspaceState>().0.open_in_finder(&path))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn workspace_open_in_editor(app: AppHandle, path: PathBuf, editor: String) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || app.state::<WorkspaceState>().0.open_in_editor(&path, &editor))
        .await
        .map_err(|e| e.to_string())?
}

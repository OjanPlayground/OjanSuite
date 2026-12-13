//! Release IPC (`release_*`), ported from OjanRelease. Catalog logic lives in release-core.
use release_core::{Catalog, Snapshot};
use tauri::{AppHandle, Emitter, Manager, State};

pub struct ReleaseState(pub Catalog);

#[tauri::command]
pub fn release_get_state(state: State<ReleaseState>) -> Snapshot {
    state.0.snapshot()
}

#[tauri::command]
pub fn release_add_sources(state: State<ReleaseState>, folders: Vec<String>, files: Vec<String>) -> Result<Snapshot, String> {
    state.0.add_sources(folders, files)
}

#[tauri::command]
pub fn release_remove_source(state: State<ReleaseState>, path: String) -> Result<Snapshot, String> {
    state.0.remove_source(path)
}

#[tauri::command]
pub fn release_start_scan(app: AppHandle, state: State<ReleaseState>) -> Result<(), String> {
    state.0.begin_scan()?;
    std::thread::spawn(move || {
        let st = app.state::<ReleaseState>();
        st.0.run_scan(|done, total, file| {
            let _ = app.emit("release:scan_progress", serde_json::json!({ "done": done, "total": total, "file": file }));
        });
        let _ = app.emit("release:scan_done", ());
    });
    Ok(())
}

#[tauri::command]
pub fn release_set_note(state: State<ReleaseState>, path: String, note: String) -> Result<Snapshot, String> {
    state.0.set_note(path, note)
}

#[tauri::command]
pub fn release_set_manual(state: State<ReleaseState>, path: String, version: Option<String>, build: Option<String>) -> Result<Snapshot, String> {
    state.0.set_manual(path, version, build)
}

#[tauri::command]
pub fn release_set_alias(state: State<ReleaseState>, key: String, alias: Option<String>) -> Result<Snapshot, String> {
    state.0.set_alias(key, alias)
}

#[tauri::command]
pub fn release_set_tool_path(state: State<ReleaseState>, kind: String, path: Option<String>) -> Result<Snapshot, String> {
    state.0.set_tool_path(kind, path)
}

#[tauri::command]
pub fn release_reveal(state: State<ReleaseState>, path: String) -> Result<(), String> {
    state.0.reveal(&path)
}

#[tauri::command]
pub fn release_copy_path(state: State<ReleaseState>, path: String) -> Result<(), String> {
    state.0.copy_path(&path)
}

#[tauri::command]
pub fn release_set_play_credentials(state: State<ReleaseState>, path: String) -> Result<Snapshot, String> {
    state.0.set_play_credentials(path)
}

#[tauri::command]
pub fn release_set_asc_credentials(state: State<ReleaseState>, key_id: String, issuer_id: String, path: String) -> Result<Snapshot, String> {
    state.0.set_asc_credentials(key_id, issuer_id, path)
}

#[tauri::command]
pub fn release_clear_credentials(state: State<ReleaseState>, kind: String) -> Result<Snapshot, String> {
    state.0.clear_credentials(kind)
}

/// Starts one upload the user confirmed. Validation happens before any network call.
#[tauri::command]
pub fn release_start_upload(
    app: AppHandle,
    state: State<ReleaseState>,
    path: String,
    target: String,
    app_key: String,
    package: Option<String>,
    status: Option<String>,
) -> Result<(), String> {
    let job = state.0.prepare_upload(path, target, app_key, package, status)?;
    std::thread::spawn(move || {
        let (path, target) = (job.path.clone(), job.target.clone());
        let st = app.state::<ReleaseState>();
        let (ok, message) = st.0.run_upload(job, |sent, total| {
            let _ = app.emit("release:upload_progress", serde_json::json!({ "path": path, "sent": sent, "total": total }));
        });
        let _ = app.emit("release:upload_done", serde_json::json!({ "path": path, "target": target, "ok": ok, "message": message }));
    });
    Ok(())
}

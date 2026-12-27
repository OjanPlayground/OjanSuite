use serde_json::Value;

#[tauri::command]
pub async fn resources_status(refresh: bool) -> Result<Value, String> {
    tauri::async_runtime::spawn_blocking(move || {
        if refresh {
            resource_core::sample(false).map_err(|e| e.to_string())
        } else {
            Ok(resource_core::status())
        }
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn resources_configure(key: String, enabled: bool) -> Result<Value, String> {
    tauri::async_runtime::spawn_blocking(move || {
        resource_core::configure(&key, enabled).map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub fn resources_requested() -> bool {
    let path = resource_core::root().join("show-resources");
    let recent = path
        .metadata()
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.elapsed().ok())
        .is_some_and(|d| d.as_secs() < 60);
    recent && std::fs::remove_file(path).is_ok()
}

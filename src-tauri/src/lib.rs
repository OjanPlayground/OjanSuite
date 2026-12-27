//! OjanSuite shell: one Tauri v2 app hosting six independent module states.
//! IPC is namespaced (`cleaner_*`, `shield_*`, `pdf_*`, `release_*`, `workspace_*`, `resources_*`, `shared_*`).
mod cleaner;
mod pdf;
mod release;
mod resources;
mod shared;
mod shield;
mod workspace;

use std::sync::{Arc, Mutex};
use tauri::http::{header, Response, StatusCode};
use tauri::{Emitter, Manager};

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let engine: pdf::SharedEngine = Arc::new(Mutex::new(
        pdf_engine::Engine::new().expect("PDFium tidak ditemukan (vendor/pdfium/lib)"),
    ));
    let protocol_engine = engine.clone();

    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .manage(cleaner::CleanerState::default())
        .manage(shield::ShieldState::default())
        .manage(engine)
        .manage(pdf::Converters {
            jobs: pdf_engine::jobs::JobQueue::new(2),
            ocr: Arc::from(pdf_engine::ocr::default_provider()),
        })
        .setup(|app| {
            let data = app.path().app_data_dir()?;
            app.manage(release::ReleaseState(release_core::Catalog::open(&data.join("release"))?));
            let suggested = app.path().home_dir().ok().map(|p| p.join("Projects"));
            app.manage(workspace::WorkspaceState(workspace_core::Workspace::open(
                data.join("workspace/settings.json"),
                suggested,
            )));

            // Forward PDF conversion job progress to the webview.
            let mut rx = app.state::<pdf::Converters>().jobs.subscribe();
            let handle = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                loop {
                    match rx.recv().await {
                        Ok(event) => {
                            let _ = handle.emit("pdf:job", event);
                        }
                        Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                        Err(_) => break,
                    }
                }
            });
            Ok(())
        })
        // `pdfpage://localhost/<url-encoded absolute path>?page=N&width=W` → PNG
        .register_asynchronous_uri_scheme_protocol("pdfpage", move |_ctx, request, responder| {
            let engine = protocol_engine.clone();
            let uri = request.uri().clone();
            tauri::async_runtime::spawn_blocking(move || {
                let response = match pdf::render_page(&engine, &uri) {
                    Ok(png) => Response::builder().header(header::CONTENT_TYPE, "image/png").body(png),
                    Err(e) => Response::builder()
                        .status(StatusCode::BAD_REQUEST)
                        .body(format!("{e:#}").into_bytes()),
                };
                responder.respond(response.expect("valid response"));
            });
        })
        .invoke_handler(tauri::generate_handler![
            shared::shared_reveal_in_finder,
            shared::shared_open_fda_settings,
            shared::shared_open_system_settings,
            shared::shared_copy_text,
            shared::shared_get_prefs,
            resources::resources_status,
            resources::resources_configure,
            resources::resources_requested,
            shared::shared_set_prefs,
            cleaner::cleaner_get_disk_overview,
            cleaner::cleaner_start_scan,
            cleaner::cleaner_cancel_scan,
            cleaner::cleaner_preview_cleanup,
            cleaner::cleaner_execute_trash,
            cleaner::cleaner_run_maintenance,
            cleaner::cleaner_export_markdown_report,
            shield::shield_run_vulnerability_audit,
            shield::shield_start_malware_scan,
            shield::shield_cancel_malware_scan,
            shield::shield_whitelist_path,
            shield::shield_toggle_ransomware_guard,
            shield::shield_get_ransomware_status,
            shield::shield_list_network_connections,
            shield::shield_inspect_media_access,
            shield::shield_analyze_scam,
            shield::shield_quarantine_file,
            shield::shield_list_quarantine,
            shield::shield_restore_quarantine,
            shield::shield_delete_quarantine,
            shield::shield_shred_files,
            shield::shield_vault_status,
            shield::shield_vault_unlock,
            shield::shield_vault_lock,
            shield::shield_vault_list,
            shield::shield_vault_add,
            shield::shield_vault_delete,
            shield::shield_generate_password,
            shield::shield_check_password_breach,
            shield::shield_export_security_report,
            shield::shield_audit_persistence,
            pdf::pdf_open_pdf,
            pdf::pdf_compose,
            pdf::pdf_split,
            pdf::pdf_convert_files,
            pdf::pdf_convert_to_docx,
            pdf::pdf_cancel_job,
            pdf::pdf_edit,
            pdf::pdf_page_objects,
            pdf::pdf_unlock_pdf,
            pdf::pdf_save_copy,
            release::release_get_state,
            release::release_add_sources,
            release::release_remove_source,
            release::release_start_scan,
            release::release_set_note,
            release::release_set_manual,
            release::release_set_alias,
            release::release_set_tool_path,
            release::release_reveal,
            release::release_copy_path,
            release::release_set_play_credentials,
            release::release_set_asc_credentials,
            release::release_clear_credentials,
            release::release_start_upload,
            workspace::workspace_startup,
            workspace::workspace_choose_root_path,
            workspace::workspace_scan_repositories,
            workspace::workspace_checkout_readiness,
            workspace::workspace_save_preferences,
            workspace::workspace_save_ports,
            workspace::workspace_open_in_finder,
            workspace::workspace_open_in_editor,
        ])
        .run(tauri::generate_context!())
        .expect("OjanSuite gagal dijalankan");
}

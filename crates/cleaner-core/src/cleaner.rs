use crate::macos_meta::dir_size_fast;
use crate::models::{
    CleanupResult, DryRunPreview, MaintenanceCmdId, MaintenanceLogLine, MaintenanceResult,
    ScanModule,
};
use crate::safety::validate_path_for_cleanup;
use std::path::PathBuf;
use std::process::Stdio;
use std::sync::atomic::AtomicBool;
use std::sync::Mutex;
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::Command;

/// Dry-run validation before any Trash action. Zero filesystem side effects.
pub fn preview_cleanup(paths: &[PathBuf]) -> DryRunPreview {
    let mut valid_paths = Vec::new();
    let mut rejected_paths = Vec::new();
    let mut total_bytes = 0u64;

    let dummy_restricted = Mutex::new(Vec::new());
    let dummy_cancel = AtomicBool::new(false);

    for path in paths {
        match validate_path_for_cleanup(path) {
            Ok(canonical) => {
                let sz = dir_size_fast(&canonical, ScanModule::Disk, &dummy_restricted, &dummy_cancel);
                total_bytes = total_bytes.saturating_add(sz);
                valid_paths.push(canonical);
            }
            Err(err) => {
                rejected_paths.push((path.clone(), err.to_string()));
            }
        }
    }

    let item_count = valid_paths.len();
    DryRunPreview {
        valid_paths,
        rejected_paths,
        total_bytes,
        item_count,
    }
}

/// Safely moves validated paths to macOS Finder Trash (reversible).
/// Every path is re-validated against `safety::validate_path_for_cleanup` right before trashing.
pub fn execute_trash(paths: &[PathBuf]) -> CleanupResult {
    let mut trashed_paths = Vec::new();
    let mut failed_paths = Vec::new();
    let mut freed_bytes = 0u64;

    let dummy_restricted = Mutex::new(Vec::new());
    let dummy_cancel = AtomicBool::new(false);

    for path in paths {
        let canonical = match validate_path_for_cleanup(path) {
            Ok(c) => c,
            Err(err) => {
                failed_paths.push((path.clone(), err.to_string()));
                continue;
            }
        };

        let sz = dir_size_fast(&canonical, ScanModule::Disk, &dummy_restricted, &dummy_cancel);

        match trash::delete(&canonical) {
            Ok(()) => {
                freed_bytes = freed_bytes.saturating_add(sz);
                trashed_paths.push(canonical);
            }
            Err(err) => {
                failed_paths.push((canonical, format!("Gagal memindahkan ke Trash: {}", err)));
            }
        }
    }

    CleanupResult {
        trashed_paths,
        failed_paths,
        freed_bytes,
    }
}

/// Runs an allowlisted official maintenance CLI command and streams stdout/stderr live.
/// Never executes arbitrary shell strings.
pub async fn run_maintenance_command<F>(
    cmd_id: MaintenanceCmdId,
    mut on_log: F,
) -> MaintenanceResult
where
    F: FnMut(MaintenanceLogLine) + Send,
{
    let (program, args) = cmd_id.program_and_args();
    let command_display = cmd_id.display_command().to_string();
    let mut output_lines = Vec::new();

    let mut child = match Command::new(program)
        .args(args)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
    {
        Ok(c) => c,
        Err(e) => {
            let msg = format!("Gagal menjalankan `{}`: {}", program, e);
            on_log(MaintenanceLogLine {
                cmd_id,
                stream: "stderr".to_string(),
                line: msg.clone(),
            });
            output_lines.push(msg);
            return MaintenanceResult {
                cmd_id,
                command_display,
                exit_code: None,
                success: false,
                output_lines,
            };
        }
    };

    let stdout = child.stdout.take();
    let stderr = child.stderr.take();

    let mut stdout_reader = stdout.map(|s| BufReader::new(s).lines());
    let mut stderr_reader = stderr.map(|s| BufReader::new(s).lines());

    loop {
        tokio::select! {
            res = async {
                match stdout_reader.as_mut() {
                    Some(r) => r.next_line().await,
                    None => Ok(None),
                }
            }, if stdout_reader.is_some() => {
                match res {
                    Ok(Some(line)) => {
                        on_log(MaintenanceLogLine {
                            cmd_id,
                            stream: "stdout".to_string(),
                            line: line.clone(),
                        });
                        output_lines.push(line);
                    }
                    _ => stdout_reader = None,
                }
            }
            res = async {
                match stderr_reader.as_mut() {
                    Some(r) => r.next_line().await,
                    None => Ok(None),
                }
            }, if stderr_reader.is_some() => {
                match res {
                    Ok(Some(line)) => {
                        on_log(MaintenanceLogLine {
                            cmd_id,
                            stream: "stderr".to_string(),
                            line: line.clone(),
                        });
                        output_lines.push(line);
                    }
                    _ => stderr_reader = None,
                }
            }
            else => break,
        }
    }

    let status = child.wait().await.ok();
    let exit_code = status.and_then(|s| s.code());
    let success = status.map(|s| s.success()).unwrap_or(false);

    MaintenanceResult {
        cmd_id,
        command_display,
        exit_code,
        success,
        output_lines,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn preview_rejects_protected_system_paths() {
        let preview = preview_cleanup(&[
            PathBuf::from("/System"),
            PathBuf::from("/usr/bin"),
            PathBuf::from("/private/var/vm"),
        ]);
        assert_eq!(preview.valid_paths.len(), 0);
        assert_eq!(preview.rejected_paths.len(), 3);
    }

    #[test]
    fn execute_trash_refuses_protected_paths_without_side_effects() {
        let res = execute_trash(&[PathBuf::from("/System"), PathBuf::from("/bin")]);
        assert!(res.trashed_paths.is_empty());
        assert_eq!(res.failed_paths.len(), 2);
        assert!(Path::new("/System").exists());
    }
}

use crate::models::MediaAccessEvent;
use chrono::Utc;
use std::collections::BTreeSet;
use std::process::Command;

/// Inspects live macOS camera and microphone activation using `ioreg` & `lsof` (100% read-only).
pub fn inspect_webcam_and_mic_status() -> Vec<MediaAccessEvent> {
    let now = Utc::now();
    let mut cam_procs = BTreeSet::new();
    let mut mic_procs = BTreeSet::new();

    // 1. Check Apple Camera hardware state via ioreg (AppleH13CamIn / AppleCameraInterface)
    let mut cam_hw_active = false;
    if let Ok(out) = Command::new("ioreg")
        .args(["-r", "-c", "IOService", "-n", "AppleH13CamIn"])
        .output()
    {
        let text = String::from_utf8_lossy(&out.stdout);
        if text.contains("\"FrontCameraStreaming\" = Yes")
            || text.contains("\"BackCameraStreaming\" = Yes")
            || text.contains("\"PowerState\" = 1")
        {
            cam_hw_active = true;
        }
    }

    // 2. Check processes holding camera/VDC or CoreAudio/CMIO handles via `lsof`
    if let Ok(out) = Command::new("lsof").args(["-n"]).output() {
        let text = String::from_utf8_lossy(&out.stdout);
        for line in text.lines() {
            if line.contains("AppleCamera") || line.contains("VDC.plugin") || line.contains("CMIOUnits") {
                if let Some(proc_name) = line.split_whitespace().next() {
                    if !matches!(proc_name, "VDCAssistant" | "AppleCameraAssistant" | "cameracaptured") {
                        cam_procs.insert(proc_name.to_string());
                    }
                }
            }
            if line.contains("CoreAudio") && (line.contains("AudioCapture") || line.contains("AVFAudio")) {
                if let Some(proc_name) = line.split_whitespace().next() {
                    if !matches!(proc_name, "coreaudiod" | "audiomxd") {
                        mic_procs.insert(proc_name.to_string());
                    }
                }
            }
        }
    }

    // 3. Also check `pmset -g assertions` for active audio/camera assertions (fast & reliable on macOS)
    if let Ok(out) = Command::new("pmset").args(["-g", "assertions"]).output() {
        let text = String::from_utf8_lossy(&out.stdout);
        for line in text.lines() {
            if line.contains("coreaudiod") && line.contains("audio-in") {
                mic_procs.insert("Audio Input Active (coreaudiod)".to_string());
            }
        }
    }

    vec![
        MediaAccessEvent {
            device: "webcam".to_string(),
            active: cam_hw_active || !cam_procs.is_empty(),
            processes: cam_procs.into_iter().collect(),
            checked_at: now,
        },
        MediaAccessEvent {
            device: "microphone".to_string(),
            active: !mic_procs.is_empty(),
            processes: mic_procs.into_iter().collect(),
            checked_at: now,
        },
    ]
}

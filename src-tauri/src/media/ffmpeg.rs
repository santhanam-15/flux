use std::path::PathBuf;
use std::process::Stdio;
use tokio::process::Command;

use crate::core::models::EngineInfo;
use crate::core::validation::apply_no_window_tokio;

pub fn locate_ffmpeg() -> String {
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let local = dir.join("ffmpeg.exe");
            if local.is_file() {
                return local.to_string_lossy().to_string();
            }
        }
    }

    let fallback_candidates = [
        r"D:\I FILES\projects\yd\ffmpeg.exe",
        r"C:\ffmpeg\bin\ffmpeg.exe",
    ];
    for candidate in fallback_candidates {
        if PathBuf::from(candidate).is_file() {
            return candidate.to_string();
        }
    }

    "ffmpeg".to_string()
}

pub fn locate_ffprobe() -> Option<String> {
    let ffmpeg = locate_ffmpeg();
    if let Some(parent) = PathBuf::from(&ffmpeg).parent() {
        let probe = parent.join("ffprobe.exe");
        if probe.is_file() {
            return Some(probe.to_string_lossy().to_string());
        }
    }
    None
}

pub async fn check_ffmpeg_health() -> EngineInfo {
    let bin = locate_ffmpeg();
    let mut cmd = Command::new(&bin);
    apply_no_window_tokio(&mut cmd);
    cmd.arg("-version")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    match cmd.output().await {
        Ok(out) if out.status.success() => {
            let first_line = String::from_utf8_lossy(&out.stdout)
                .lines()
                .next()
                .unwrap_or("ffmpeg")
                .to_string();
            let version = first_line
                .split_whitespace()
                .nth(2)
                .map(String::from)
                .or(Some(first_line));
            EngineInfo {
                available: true,
                version,
                message: "Connected".into(),
            }
        }
        Ok(out) => EngineInfo {
            available: false,
            version: None,
            message: String::from_utf8_lossy(&out.stderr).trim().to_string(),
        },
        Err(e) => EngineInfo {
            available: false,
            version: None,
            message: format!("Not found ({e})"),
        },
    }
}

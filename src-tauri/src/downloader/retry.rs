use sha2::{Digest, Sha256};
use std::fs::File;
use std::io::Read;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::core::errors::FluxError;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ErrorCategory {
    /// Network drop, DNS failure, socket timeout, or 30s stall.
    NetworkOrTimeout,
    /// HTTP 403 Forbidden or expired signed URL; requires re-fetching info/URL.
    ForbiddenOrExpired,
    /// HTTP 429 Too Many Requests; requires longer growing delay.
    RateLimited,
    /// HTTP 416 Range Not Satisfiable or corrupt .part file; delete .part and restart from 0.
    CorruptPart,
    /// Disk full, permission denied, private/unavailable video, etc.; fail immediately.
    Permanent,
}

pub fn classify_error(stderr: &str) -> ErrorCategory {
    let lower = stderr.to_lowercase();

    if lower.contains("no space left on device")
        || lower.contains("disk full")
        || lower.contains("permission denied")
        || lower.contains("access is denied")
        || lower.contains("private video")
        || lower.contains("video unavailable")
        || lower.contains("this video is unavailable")
        || lower.contains("account associated with this video has been terminated")
        || lower.contains("has been removed")
        || lower.contains("sign in to confirm your age")
        || lower.contains("members-only")
        || lower.contains("unsupported url")
    {
        return ErrorCategory::Permanent;
    }

    if lower.contains("http error 416")
        || lower.contains("416")
            && (lower.contains("range") || lower.contains("requested range"))
        || lower.contains("corrupt")
        || lower.contains("unable to resume")
    {
        return ErrorCategory::CorruptPart;
    }

    if lower.contains("http error 429") || lower.contains("too many requests") {
        return ErrorCategory::RateLimited;
    }

    if lower.contains("http error 403")
        || lower.contains("403 forbidden")
        || lower.contains("expired")
    {
        return ErrorCategory::ForbiddenOrExpired;
    }

    ErrorCategory::NetworkOrTimeout
}

/// Returns capped exponential backoff in seconds with +/- 20% jitter:
/// Base schedule: 2s, 5s, 15s, 30s, 60s.
pub fn backoff_seconds(attempt: u32, category: &ErrorCategory) -> u64 {
    const SCHEDULE: [u64; 5] = [2, 5, 15, 30, 60];
    let idx = (attempt.saturating_sub(1) as usize).min(SCHEDULE.len() - 1);
    let mut base = SCHEDULE[idx];

    if *category == ErrorCategory::RateLimited {
        base = (base * 2).min(120);
    }

    // Simple deterministic-free jitter using subsec_nanos
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.subsec_nanos())
        .unwrap_or(0);
    // Map nanos % 41 to -20%..=+20%
    let pct_offset = (nanos % 41) as i64 - 20;
    let jittered = (base as i64 * (100 + pct_offset)) / 100;
    jittered.max(1) as u64
}

pub fn compute_file_sha256(path: &Path) -> Result<String, FluxError> {
    let mut file = File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 65536];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    let digest = hasher.finalize();
    Ok(digest.iter().map(|b| format!("{b:02x}")).collect())
}

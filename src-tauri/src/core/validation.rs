use std::path::{Path, PathBuf};
use url::Url;

use crate::core::errors::FluxError;

pub fn validate_http_url(raw: &str) -> Result<Url, FluxError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(FluxError::InvalidUrl("URL cannot be empty".into()));
    }
    let parsed = Url::parse(trimmed)
        .map_err(|e| FluxError::InvalidUrl(format!("Malformed URL: {e}")))?;

    match parsed.scheme() {
        "http" | "https" => Ok(parsed),
        other => Err(FluxError::InvalidUrl(format!(
            "Unsupported URL scheme '{other}'. Only http and https are supported."
        ))),
    }
}

pub fn validate_save_directory(raw: &str) -> Result<PathBuf, FluxError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(FluxError::InvalidPath("Save directory cannot be empty".into()));
    }
    let path = PathBuf::from(trimmed);
    if !path.is_absolute() {
        return Err(FluxError::InvalidPath(
            "Save directory must be an absolute path".into(),
        ));
    }
    if !path.exists() {
        std::fs::create_dir_all(&path).map_err(|e| {
            FluxError::InvalidPath(format!("Cannot create directory '{}': {e}", path.display()))
        })?;
    }
    if !path.is_dir() {
        return Err(FluxError::InvalidPath(format!(
            "'{}' is not a directory",
            path.display()
        )));
    }
    // Verify write permission with a temporary probe file
    let probe = path.join(".flux_write_probe");
    std::fs::write(&probe, b"")
        .map_err(|e| FluxError::InvalidPath(format!("Directory is not writable: {e}")))?;
    let _ = std::fs::remove_file(&probe);
    Ok(path)
}

pub fn validate_existing_file(raw: &str) -> Result<PathBuf, FluxError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(FluxError::InvalidPath("File path cannot be empty".into()));
    }
    let path = PathBuf::from(trimmed);
    if !path.exists() || !path.is_file() {
        return Err(FluxError::InvalidPath(format!(
            "File does not exist: {}",
            path.display()
        )));
    }
    Ok(path)
}

pub fn sanitize_filename(name: &str) -> String {
    let invalid = ['<', '>', ':', '"', '/', '\\', '|', '?', '*'];
    let cleaned: String = name
        .chars()
        .map(|c| if invalid.contains(&c) || c.is_control() { '_' } else { c })
        .collect();
    let trimmed = cleaned.trim().trim_end_matches('.');
    if trimmed.is_empty() {
        "flux_media".to_string()
    } else {
        trimmed.chars().take(160).collect()
    }
}

pub fn normalize_windows_path(path: &Path) -> String {
    path.to_string_lossy().replace('/', "\\")
}

#[cfg(windows)]
pub fn apply_no_window_tokio(cmd: &mut tokio::process::Command) {
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    cmd.creation_flags(CREATE_NO_WINDOW);
}

#[cfg(not(windows))]
pub fn apply_no_window_tokio(_cmd: &mut tokio::process::Command) {}

#[cfg(windows)]
pub fn apply_no_window_std(cmd: &mut std::process::Command) {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    cmd.creation_flags(CREATE_NO_WINDOW);
}

#[cfg(not(windows))]
pub fn apply_no_window_std(_cmd: &mut std::process::Command) {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_http_and_https_urls() {
        assert!(validate_http_url("https://www.youtube.com/watch?v=dQw4w9WgXcQ").is_ok());
        assert!(validate_http_url("http://example.com/video").is_ok());
        assert!(validate_http_url("ftp://example.com/file").is_err());
        assert!(validate_http_url("not a url").is_err());
        assert!(validate_http_url("   ").is_err());
    }

    #[test]
    fn sanitizes_windows_filenames() {
        assert_eq!(sanitize_filename("My: Video <2026>?*"), "My_ Video _2026___");
        assert_eq!(sanitize_filename("..."), "flux_media");
        assert_eq!(sanitize_filename("   "), "flux_media");
    }
}


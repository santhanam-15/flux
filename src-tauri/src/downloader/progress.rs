#[derive(Debug, Clone, PartialEq)]
pub struct ProgressUpdate {
    pub percent: f64,
    pub speed_bytes_per_sec: u64,
    pub downloaded_bytes: Option<u64>,
    pub total_bytes: Option<u64>,
}

/// Parses a structured yt-dlp progress line emitted via:
/// `--progress-template "download:FLUX_PROG|%(progress._percent_str)s|%(progress.speed)s|%(progress.downloaded_bytes)s|%(progress.total_bytes)s"`
pub fn parse_progress_line(line: &str) -> Option<ProgressUpdate> {
    let trimmed = line.trim();
    if !trimmed.starts_with("FLUX_PROG|") {
        return None;
    }
    let parts: Vec<&str> = trimmed.split('|').collect();
    if parts.len() < 3 {
        return None;
    }

    let pct_str = parts[1].trim().trim_end_matches('%');
    let percent = pct_str.parse::<f64>().unwrap_or(0.0).clamp(0.0, 100.0);

    let speed_bytes_per_sec = parts[2]
        .trim()
        .parse::<f64>()
        .map(|s| s.max(0.0) as u64)
        .unwrap_or(0);

    let downloaded_bytes = parts
        .get(3)
        .and_then(|s| s.trim().parse::<f64>().ok())
        .map(|b| b.max(0.0) as u64);

    let total_bytes = parts
        .get(4)
        .and_then(|s| s.trim().parse::<f64>().ok())
        .map(|b| b.max(0.0) as u64);

    Some(ProgressUpdate {
        percent,
        speed_bytes_per_sec,
        downloaded_bytes,
        total_bytes,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_valid_progress_line() {
        let upd = parse_progress_line("FLUX_PROG| 42.5%|1572864.0|1048576|2467237").unwrap();
        assert!((upd.percent - 42.5).abs() < 0.01);
        assert_eq!(upd.speed_bytes_per_sec, 1_572_864);
        assert_eq!(upd.downloaded_bytes, Some(1_048_576));
        assert_eq!(upd.total_bytes, Some(2_467_237));
    }

    #[test]
    fn ignores_non_progress_lines() {
        assert!(parse_progress_line("[download] Destination: out.mp4").is_none());
        assert!(parse_progress_line("FLUX_PROG|only_one").is_none());
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct ProgressUpdate {
    pub percent: f64,
    pub speed_bytes_per_sec: u64,
}

/// Parses a structured yt-dlp progress line emitted via:
/// `--progress-template "download:FLUX_PROG|%(progress._percent_str)s|%(progress.speed)s"`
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

    Some(ProgressUpdate {
        percent,
        speed_bytes_per_sec,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_valid_progress_line() {
        let upd = parse_progress_line("FLUX_PROG| 42.5%|1572864.0").unwrap();
        assert!((upd.percent - 42.5).abs() < 0.01);
        assert_eq!(upd.speed_bytes_per_sec, 1_572_864);
    }

    #[test]
    fn ignores_non_progress_lines() {
        assert!(parse_progress_line("[download] Destination: out.mp4").is_none());
        assert!(parse_progress_line("FLUX_PROG|only_one").is_none());
    }
}


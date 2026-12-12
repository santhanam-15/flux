/// Build yt-dlp subtitle CLI flags from user preferences.
/// `mode` can be `"off"`, `"separate"`, or `"embed"`.
pub fn build_ytdlp_subtitle_args(
    mode: &str,
    enabled: bool,
    language: &str,
    sub_type: &str,
) -> Vec<String> {
    let effective_mode = match mode {
        "off" => return Vec::new(),
        "separate" | "embed" => mode,
        _ if enabled => "separate",
        _ => return Vec::new(),
    };

    let mut args = Vec::new();
    match sub_type {
        "manual" => args.push("--write-subs".into()),
        "auto" => args.push("--write-auto-subs".into()),
        _ => {
            args.push("--write-subs".into());
            args.push("--write-auto-subs".into());
        }
    }

    let lang = if language.trim().is_empty() || language == "all" {
        "all".to_string()
    } else {
        language.trim().to_string()
    };

    args.push("--sub-langs".into());
    args.push(lang);
    args.push("--convert-subs".into());
    args.push("srt".into());

    if effective_mode == "embed" {
        args.push("--embed-subs".into());
    }

    args
}

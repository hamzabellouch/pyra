use crate::platform::common::{base64_encode, clean_app_id, MediaInfo};
use std::process::Command;
use std::sync::Mutex;

#[derive(Default)]
struct ThumbCache {
    key: String,
    data_url: Option<String>,
}

static THUMB_CACHE: Mutex<ThumbCache> = Mutex::new(ThumbCache {
    key: String::new(),
    data_url: None,
});

fn clear_thumb_cache() {
    let mut cache = THUMB_CACHE.lock().unwrap();
    if !cache.key.is_empty() || cache.data_url.is_some() {
        cache.key.clear();
        cache.data_url = None;
    }
}

fn run_cmd(bin: &str, args: &[&str]) -> Option<String> {
    let out = Command::new(bin).args(args).output().ok()?;
    if !out.status.success() {
        return None;
    }
    Some(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

fn parse_f64_ms(s: &str) -> u64 {
    let v = s.trim().parse::<f64>().unwrap_or(0.0);
    if v <= 0.0 || !v.is_finite() {
        0
    } else {
        (v * 1000.0).round() as u64
    }
}

/// Primary source on macOS: `nowplaying-cli` (supports Chrome, Safari, YouTube, Spotify, Music + artwork + seek).
fn get_via_nowplaying_cli() -> Option<MediaInfo> {
    let raw = run_cmd(
        "nowplaying-cli",
        &[
            "get",
            "title",
            "artist",
            "duration",
            "elapsedTime",
            "playbackRate",
            "client",
        ],
    )?;
    let lines: Vec<&str> = raw.lines().collect();
    if lines.len() < 6 {
        return None;
    }
    let clean = |s: &str| {
        let t = s.trim();
        if t == "null" || t == "(null)" {
            String::new()
        } else {
            t.to_string()
        }
    };
    let title = clean(lines[0]);
    let artist = clean(lines[1]);
    let duration_ms = parse_f64_ms(lines[2]);
    let position_ms = parse_f64_ms(lines[3]).min(duration_ms.max(parse_f64_ms(lines[3])));
    let playing = lines[4].trim().parse::<f64>().unwrap_or(0.0) > 0.0;
    let app = clean_app_id(&clean(lines[5]));
    let active = !title.trim().is_empty() || playing;

    if !active {
        clear_thumb_cache();
        return Some(MediaInfo::default());
    }

    let key = format!("{app}|{title}|{artist}");
    let thumbnail = {
        let mut cache = THUMB_CACHE.lock().unwrap();
        if cache.key != key {
            cache.key = key;
            cache.data_url = run_cmd("nowplaying-cli", &["get", "artworkData"]).and_then(|b64| {
                let cleaned = b64.trim();
                if cleaned.is_empty() || cleaned == "null" || cleaned == "(null)" {
                    None
                } else {
                    let mime = run_cmd("nowplaying-cli", &["get", "artworkMIMEType"])
                        .filter(|m| m.starts_with("image/"))
                        .unwrap_or_else(|| "image/jpeg".into());
                    Some(format!("data:{mime};base64,{cleaned}"))
                }
            });
        }
        cache.data_url.clone()
    };

    Some(MediaInfo {
        active,
        playing,
        title,
        artist,
        app,
        position_ms,
        duration_ms,
        thumbnail,
    })
}

/// Built-in zero-dependency fallback using AppleScript for Spotify & Apple Music.
fn get_via_osascript() -> MediaInfo {
    let script = r#"
if application "Spotify" is running then
  tell application "Spotify"
    if player state is playing or player state is paused then
      set st to "paused"
      if player state is playing then set st to "playing"
      return "Spotify" & "|||" & st & "|||" & (name of current track) & "|||" & (artist of current track) & "|||" & ((player position) as text) & "|||" & (((duration of current track) / 1000) as text)
    end if
  end tell
end if
if application "Music" is running then
  tell application "Music"
    if player state is playing or player state is paused then
      set st to "paused"
      if player state is playing then set st to "playing"
      return "Music" & "|||" & st & "|||" & (name of current track) & "|||" & (artist of current track) & "|||" & ((player position) as text) & "|||" & ((duration of current track) as text)
    end if
  end tell
end if
return ""
"#;
    let Some(out) = run_cmd("osascript", &["-e", script]) else {
        clear_thumb_cache();
        return MediaInfo::default();
    };
    if out.is_empty() {
        clear_thumb_cache();
        return MediaInfo::default();
    }
    let parts: Vec<&str> = out.split("|||").collect();
    if parts.len() < 6 {
        return MediaInfo::default();
    }
    let app = parts[0].to_string();
    let playing = parts[1] == "playing";
    let title = parts[2].to_string();
    let artist = parts[3].to_string();
    let position_ms = parse_f64_ms(parts[4]);
    let duration_ms = parse_f64_ms(parts[5]);
    let active = !title.trim().is_empty() || playing;

    let thumbnail = if active && app == "Spotify" {
        let key = format!("{app}|{title}|{artist}");
        let mut cache = THUMB_CACHE.lock().unwrap();
        if cache.key != key {
            cache.key = key;
            cache.data_url = run_cmd(
                "osascript",
                &[
                    "-e",
                    r#"tell application "Spotify" to get artwork url of current track"#,
                ],
            )
            .and_then(|url| {
                if !url.starts_with("http") {
                    return None;
                }
                let bytes = Command::new("curl")
                    .args(["-fsSL", "--max-time", "3", &url])
                    .output()
                    .ok()?;
                if !bytes.status.success() || bytes.stdout.is_empty() || bytes.stdout.len() > 450_000
                {
                    return None;
                }
                Some(format!("data:image/jpeg;base64,{}", base64_encode(&bytes.stdout)))
            });
        }
        cache.data_url.clone()
    } else {
        None
    };

    MediaInfo {
        active,
        playing,
        title,
        artist,
        app,
        position_ms,
        duration_ms,
        thumbnail,
    }
}

pub fn get_media_info() -> MediaInfo {
    get_via_nowplaying_cli().unwrap_or_else(get_via_osascript)
}

pub fn get_media_info_with_thumb_key(last_emitted_key: &mut String) -> (MediaInfo, bool) {
    let mut info = get_media_info();
    if !info.active {
        last_emitted_key.clear();
        return (info, false);
    }
    let key = format!("{}|{}|{}", info.app, info.title, info.artist);
    if *last_emitted_key != key {
        *last_emitted_key = key;
        (info, true)
    } else {
        info.thumbnail = None;
        (info, false)
    }
}

pub fn media_action(action: &str, seek_ms: Option<u64>) -> MediaInfo {
    let handled_by_cli = match action {
        "toggle" => run_cmd("nowplaying-cli", &["togglePlayPause"]).is_some(),
        "play" => run_cmd("nowplaying-cli", &["play"]).is_some(),
        "pause" => run_cmd("nowplaying-cli", &["pause"]).is_some(),
        "next" => run_cmd("nowplaying-cli", &["next"]).is_some(),
        "prev" => run_cmd("nowplaying-cli", &["previous"]).is_some(),
        "seek" => {
            if let Some(ms) = seek_ms {
                let secs = format!("{:.2}", ms as f64 / 1000.0);
                run_cmd("nowplaying-cli", &["seek", &secs]).is_some()
            } else {
                false
            }
        }
        _ => false,
    };

    if !handled_by_cli {
        let cmd = match action {
            "toggle" => "playpause",
            "play" => "play",
            "pause" => "pause",
            "next" => "next track",
            "prev" => "previous track",
            "seek" => {
                let secs = seek_ms.unwrap_or(0) as f64 / 1000.0;
                let s = format!(
                    r#"if application "Spotify" is running then tell application "Spotify" to set player position to {secs}
if application "Music" is running then tell application "Music" to set player position to {secs}"#
                );
                let _ = run_cmd("osascript", &["-e", &s]);
                std::thread::sleep(std::time::Duration::from_millis(80));
                return get_media_info();
            }
            _ => return get_media_info(),
        };
        let script = format!(
            r#"if application "Spotify" is running then
  tell application "Spotify" to {cmd}
else if application "Music" is running then
  tell application "Music" to {cmd}
end if"#
        );
        let _ = run_cmd("osascript", &["-e", &script]);
    }

    std::thread::sleep(std::time::Duration::from_millis(80));
    get_media_info()
}

pub fn sample_audio_levels() -> Option<[f32; 4]> {
    None
}

pub fn stop_audio_meter() {}

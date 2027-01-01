use crate::platform::common::{base64_encode, clean_app_id, MediaInfo};
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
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

/// Resolve CLI helpers across `PATH` plus Homebrew dirs (macOS `.app` launches omit Homebrew from `PATH`).
fn find_bin(name: &str) -> Option<PathBuf> {
    if let Some(path_var) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&path_var) {
            let cand = dir.join(name);
            if is_exec(&cand) {
                return Some(cand);
            }
        }
    }
    for prefix in ["/opt/homebrew/bin", "/usr/local/bin"] {
        let cand = Path::new(prefix).join(name);
        if is_exec(&cand) {
            return Some(cand);
        }
    }
    None
}

fn is_exec(path: &Path) -> bool {
    fs::metadata(path)
        .map(|m| m.is_file() && (m.permissions().mode() & 0o111 != 0))
        .unwrap_or(false)
}

fn run_bin(bin: &Path, args: &[&str]) -> Option<String> {
    let out = Command::new(bin)
        .args(args)
        .stderr(Stdio::null())
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    Some(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

fn run_cmd(bin: &str, args: &[&str]) -> Option<String> {
    run_bin(Path::new(bin), args)
}

fn secs_to_ms(v: f64) -> u64 {
    if v <= 0.0 || !v.is_finite() {
        0
    } else {
        (v * 1000.0).round() as u64
    }
}

/// Locale-safe float-seconds parser: handles decimal comma (`,`) on Arabic/French/European macOS!
fn parse_f64_ms(s: &str) -> u64 {
    let cleaned: String = s
        .trim()
        .chars()
        .filter(|c| !c.is_whitespace() && *c != '\u{00a0}')
        .map(|c| if c == ',' { '.' } else { c })
        .collect();
    secs_to_ms(cleaned.parse::<f64>().unwrap_or(0.0))
}

fn clean_np_val(s: &str) -> String {
    let t = s.trim();
    if t == "null" || t == "(null)" {
        String::new()
    } else {
        t.to_string()
    }
}

/// Primary source on macOS (including macOS 15.4+ Sequoia / Tahoe): `media-control` (`ungive/media-control`).
/// Supports Chrome, Safari, Brave, Firefox, Edge, YouTube, Spotify, Apple Music + artwork + seek.
fn get_via_media_control(bin: &Path) -> Option<MediaInfo> {
    let raw = run_bin(bin, &["get", "--now", "--no-artwork"])?;
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed == "null" {
        clear_thumb_cache();
        return Some(MediaInfo::default());
    }

    let val: serde_json::Value = serde_json::from_str(trimmed).ok()?;
    let Some(obj) = val.as_object() else {
        clear_thumb_cache();
        return Some(MediaInfo::default());
    };

    let title = obj
        .get("title")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    let artist = obj
        .get("artist")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    let bundle = obj
        .get("bundleIdentifier")
        .or_else(|| obj.get("parentApplicationBundleIdentifier"))
        .and_then(|v| v.as_str())
        .unwrap_or("");
    let app = clean_app_id(bundle);
    let duration_ms = obj
        .get("duration")
        .and_then(|v| v.as_f64())
        .map(secs_to_ms)
        .unwrap_or(0);
    let raw_pos = obj
        .get("elapsedTimeNow")
        .or_else(|| obj.get("elapsedTime"))
        .and_then(|v| v.as_f64())
        .map(secs_to_ms)
        .unwrap_or(0);
    let position_ms = raw_pos.min(duration_ms.max(raw_pos));
    let playing = obj
        .get("playing")
        .and_then(|v| v.as_bool())
        .unwrap_or_else(|| {
            obj.get("playbackRate")
                .and_then(|v| v.as_f64())
                .unwrap_or(0.0)
                > 0.0
        });
    let active = !title.is_empty() || playing;

    if !active {
        clear_thumb_cache();
        return Some(MediaInfo::default());
    }

    let key = format!("{app}|{title}|{artist}");
    let thumbnail = {
        let mut cache = THUMB_CACHE.lock().unwrap();
        if cache.key != key {
            cache.key = key;
            cache.data_url = run_bin(bin, &["get"]).and_then(|full_raw| {
                let full: serde_json::Value = serde_json::from_str(&full_raw).ok()?;
                let b64 = full.get("artworkData")?.as_str()?.trim();
                if b64.is_empty() || b64 == "null" {
                    return None;
                }
                let mime = full
                    .get("artworkMimeType")
                    .or_else(|| full.get("artworkMIMEType"))
                    .and_then(|v| v.as_str())
                    .filter(|m| m.starts_with("image/"))
                    .unwrap_or("image/jpeg");
                Some(format!("data:{mime};base64,{b64}"))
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

/// Secondary source on macOS: `nowplaying-cli` (supports browsers, Spotify, Music + artwork + seek).
fn get_via_nowplaying_cli(bin: &Path) -> Option<MediaInfo> {
    let raw = run_bin(
        bin,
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
    let (title_s, artist_s, dur_s, pos_s, rate_s, client_s) = if lines.len() == 6 {
        (
            lines[0].to_string(),
            lines[1].to_string(),
            lines[2].to_string(),
            lines[3].to_string(),
            lines[4].to_string(),
            lines[5].to_string(),
        )
    } else {
        // Fallback when a track title/artist contains embedded newlines
        (
            run_bin(bin, &["get", "title"]).unwrap_or_default(),
            run_bin(bin, &["get", "artist"]).unwrap_or_default(),
            run_bin(bin, &["get", "duration"]).unwrap_or_default(),
            run_bin(bin, &["get", "elapsedTime"]).unwrap_or_default(),
            run_bin(bin, &["get", "playbackRate"]).unwrap_or_default(),
            run_bin(bin, &["get", "client"]).unwrap_or_default(),
        )
    };

    let title = clean_np_val(&title_s);
    let artist = clean_np_val(&artist_s);
    let duration_ms = parse_f64_ms(&clean_np_val(&dur_s));
    let raw_pos = parse_f64_ms(&clean_np_val(&pos_s));
    let position_ms = raw_pos.min(duration_ms.max(raw_pos));
    let playing = clean_np_val(&rate_s)
        .replace(',', ".")
        .parse::<f64>()
        .unwrap_or(0.0)
        > 0.0;
    let app = clean_app_id(&clean_np_val(&client_s));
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
            cache.data_url = run_bin(bin, &["get", "artworkData"]).and_then(|b64| {
                let cleaned = b64.trim();
                if cleaned.is_empty() || cleaned == "null" || cleaned == "(null)" {
                    None
                } else {
                    let mime = run_bin(bin, &["get", "artworkMIMEType"])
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

fn fetch_image_data_url(url: &str) -> Option<String> {
    if !url.starts_with("http://") && !url.starts_with("https://") {
        return None;
    }
    let out = Command::new("curl")
        .args(["-fsSL", "--max-time", "3", url])
        .output()
        .ok()?;
    if !out.status.success() || out.stdout.is_empty() || out.stdout.len() > 450_000 {
        return None;
    }
    let lower = url.to_lowercase();
    let mime = if lower.contains(".png") || out.stdout.starts_with(b"\x89PNG") {
        "image/png"
    } else if lower.contains(".webp") {
        "image/webp"
    } else {
        "image/jpeg"
    };
    Some(format!("data:{mime};base64,{}", base64_encode(&out.stdout)))
}

/// Built-in zero-dependency fallback using AppleScript for Spotify & Apple Music.
/// Prefers whichever player is actively `playing` before falling back to a `paused` player.
fn get_via_osascript() -> MediaInfo {
    let script = r#"
set sp to ""
if application "Spotify" is running then
  tell application "Spotify"
    if player state is playing then
      return "Spotify" & "|||" & "playing" & "|||" & (name of current track) & "|||" & (artist of current track) & "|||" & ((player position) as text) & "|||" & (((duration of current track) / 1000) as text)
    else if player state is paused then
      set sp to "Spotify" & "|||" & "paused" & "|||" & (name of current track) & "|||" & (artist of current track) & "|||" & ((player position) as text) & "|||" & (((duration of current track) / 1000) as text)
    end if
  end tell
end if
set mu to ""
if application "Music" is running then
  tell application "Music"
    if player state is playing then
      return "Music" & "|||" & "playing" & "|||" & (name of current track) & "|||" & (artist of current track) & "|||" & ((player position) as text) & "|||" & ((duration of current track) as text)
    else if player state is paused then
      set mu to "Music" & "|||" & "paused" & "|||" & (name of current track) & "|||" & (artist of current track) & "|||" & ((player position) as text) & "|||" & ((duration of current track) as text)
    end if
  end tell
end if
if sp is not "" then return sp
if mu is not "" then return mu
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

    if !active {
        clear_thumb_cache();
        return MediaInfo::default();
    }

    let key = format!("{app}|{title}|{artist}");
    let thumbnail = {
        let mut cache = THUMB_CACHE.lock().unwrap();
        if cache.key != key {
            cache.key = key;
            cache.data_url = if app == "Spotify" {
                run_cmd(
                    "osascript",
                    &[
                        "-e",
                        r#"tell application "Spotify" to get artwork url of current track"#,
                    ],
                )
                .and_then(|url| fetch_image_data_url(&url))
            } else {
                None
            };
        }
        cache.data_url.clone()
    };

    MediaInfo {
        active,
        playing,
        title,
        artist,
        app,
        position_ms: position_ms.min(duration_ms.max(position_ms)),
        duration_ms,
        thumbnail,
    }
}

pub fn get_media_info() -> MediaInfo {
    if let Some(mc) = find_bin("media-control") {
        if let Some(info) = get_via_media_control(&mc) {
            return info;
        }
    }
    if let Some(np) = find_bin("nowplaying-cli") {
        if let Some(info) = get_via_nowplaying_cli(&np) {
            return info;
        }
    }
    get_via_osascript()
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

fn active_osascript_player() -> Option<&'static str> {
    let script = r#"
if application "Spotify" is running then
  tell application "Spotify"
    if player state is playing then return "Spotify"
  end tell
end if
if application "Music" is running then
  tell application "Music"
    if player state is playing then return "Music"
  end tell
end if
if application "Spotify" is running then
  tell application "Spotify"
    if player state is paused then return "Spotify"
  end tell
end if
if application "Music" is running then
  tell application "Music"
    if player state is paused then return "Music"
  end tell
end if
return ""
"#;
    match run_cmd("osascript", &["-e", script]).as_deref() {
        Some("Spotify") => Some("Spotify"),
        Some("Music") => Some("Music"),
        _ => None,
    }
}

pub fn media_action(action: &str, seek_ms: Option<u64>) -> MediaInfo {
    let mut handled = false;

    if let Some(mc) = find_bin("media-control") {
        handled = match action {
            "toggle" => run_bin(&mc, &["toggle-play-pause"]).is_some(),
            "play" => run_bin(&mc, &["play"]).is_some(),
            "pause" => run_bin(&mc, &["pause"]).is_some(),
            "next" => run_bin(&mc, &["next-track"]).is_some(),
            "prev" => run_bin(&mc, &["previous-track"]).is_some(),
            "seek" => {
                if let Some(ms) = seek_ms {
                    let secs = format!("{:.2}", ms as f64 / 1000.0);
                    run_bin(&mc, &["seek", &secs]).is_some()
                } else {
                    false
                }
            }
            _ => false,
        };
    }

    if !handled {
        if let Some(np) = find_bin("nowplaying-cli") {
            handled = match action {
                "toggle" => run_bin(&np, &["togglePlayPause"]).is_some(),
                "play" => run_bin(&np, &["play"]).is_some(),
                "pause" => run_bin(&np, &["pause"]).is_some(),
                "next" => run_bin(&np, &["next"]).is_some(),
                "prev" => run_bin(&np, &["previous"]).is_some(),
                "seek" => {
                    if let Some(ms) = seek_ms {
                        let secs = format!("{:.2}", ms as f64 / 1000.0);
                        run_bin(&np, &["seek", &secs]).is_some()
                    } else {
                        false
                    }
                }
                _ => false,
            };
        }
    }

    if !handled {
        if let Some(player) = active_osascript_player() {
            if action == "seek" {
                let secs = format!("{:.2}", seek_ms.unwrap_or(0) as f64 / 1000.0);
                let s = format!(r#"tell application "{player}" to set player position to {secs}"#);
                let _ = run_cmd("osascript", &["-e", &s]);
            } else {
                let cmd = match action {
                    "toggle" => "playpause",
                    "play" => "play",
                    "pause" => "pause",
                    "next" => "next track",
                    "prev" => "previous track",
                    _ => return get_media_info(),
                };
                let s = format!(r#"tell application "{player}" to {cmd}"#);
                let _ = run_cmd("osascript", &["-e", &s]);
            }
        }
    }

    std::thread::sleep(std::time::Duration::from_millis(80));
    get_media_info()
}

pub fn sample_audio_levels() -> Option<[f32; 4]> {
    None
}

pub fn stop_audio_meter() {}

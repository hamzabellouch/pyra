use crate::platform::common::{
    clean_app_id, percent_decode_str, read_image_file_as_data_url, MediaInfo,
};
use std::path::Path;
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

const META_SEP: &str = "::PYRA_SEP::";
static WARNED_NO_PLAYERCTL: AtomicBool = AtomicBool::new(false);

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

fn load_art_url(url: &str) -> Option<String> {
    let trimmed = url.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Some(path) = trimmed.strip_prefix("file://") {
        let without_host = path.strip_prefix("localhost").unwrap_or(path);
        let decoded = percent_decode_str(without_host);
        return read_image_file_as_data_url(Path::new(&decoded), 450_000);
    }
    if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
        let out = Command::new("curl")
            .args(["-fsSL", "--max-time", "3", trimmed])
            .output()
            .ok()?;
        if !out.status.success() || out.stdout.is_empty() || out.stdout.len() > 450_000 {
            return None;
        }
        let b64 = crate::platform::common::base64_encode(&out.stdout);
        let mime = if trimmed.to_lowercase().contains(".png") {
            "image/png"
        } else if trimmed.to_lowercase().contains(".webp") {
            "image/webp"
        } else {
            "image/jpeg"
        };
        return Some(format!("data:{mime};base64,{b64}"));
    }
    None
}

/// Query active MPRIS2 media player via `playerctl` (Chrome, Firefox, Spotify, VLC, MPV, YouTube, etc.).
pub fn get_media_info() -> MediaInfo {
    get_media_info_with_thumb_key(&mut String::new()).0
}

pub fn get_media_info_with_thumb_key(last_emitted_key: &mut String) -> (MediaInfo, bool) {
    if !super::windows_ctl::cmd_in_path("playerctl") {
        if !WARNED_NO_PLAYERCTL.swap(true, Ordering::Relaxed) {
            eprintln!("[Pyra] Install playerctl to enable MPRIS media controls on Linux.");
        }
        clear_thumb_cache();
        last_emitted_key.clear();
        return (MediaInfo::default(), false);
    }

    let fmt = format!(
        "{{{{status}}}}{META_SEP}{{{{playerName}}}}{META_SEP}{{{{xesam:title}}}}{META_SEP}{{{{xesam:artist}}}}{META_SEP}{{{{position}}}}{META_SEP}{{{{mpris:length}}}}{META_SEP}{{{{mpris:artUrl}}}}"
    );
    let out = Command::new("playerctl")
        .args(["metadata", "--format", &fmt])
        .output();

    let Ok(output) = out else {
        clear_thumb_cache();
        last_emitted_key.clear();
        return (MediaInfo::default(), false);
    };
    if !output.status.success() {
        clear_thumb_cache();
        last_emitted_key.clear();
        return (MediaInfo::default(), false);
    }

    let raw = String::from_utf8_lossy(&output.stdout);
    let line = raw.lines().next().unwrap_or("").trim();
    let parts: Vec<&str> = line.split(META_SEP).collect();
    if parts.len() < 7 {
        clear_thumb_cache();
        last_emitted_key.clear();
        return (MediaInfo::default(), false);
    }

    let playing = parts[0].trim().eq_ignore_ascii_case("playing");
    let app = clean_app_id(parts[1].trim());
    let title = parts[2].trim().to_string();
    let artist = parts[3].trim().to_string();
    // MPRIS position & length are in microseconds
    let position_ms = parts[4].trim().parse::<u64>().unwrap_or(0) / 1000;
    let duration_ms = parts[5].trim().parse::<u64>().unwrap_or(0) / 1000;
    let art_url = parts[6].trim();
    let active = !title.is_empty() || playing;

    if !active {
        clear_thumb_cache();
        last_emitted_key.clear();
        return (MediaInfo::default(), false);
    }

    let key = format!("{app}|{title}|{artist}|{art_url}");
    let (thumbnail, thumb_changed) = {
        let mut cache = THUMB_CACHE.lock().unwrap();
        if cache.key != key {
            cache.key = key.clone();
            cache.data_url = load_art_url(art_url);
        }
        if *last_emitted_key != key {
            *last_emitted_key = key;
            (cache.data_url.clone(), true)
        } else {
            (None, false)
        }
    };

    (
        MediaInfo {
            active,
            playing,
            title,
            artist,
            app,
            position_ms: position_ms.min(duration_ms.max(position_ms)),
            duration_ms,
            thumbnail,
        },
        thumb_changed,
    )
}

pub fn media_action(action: &str, seek_ms: Option<u64>) -> MediaInfo {
    let mut cmd = Command::new("playerctl");
    match action {
        "toggle" => {
            let _ = cmd.arg("play-pause").status();
        }
        "play" => {
            let _ = cmd.arg("play").status();
        }
        "pause" => {
            let _ = cmd.arg("pause").status();
        }
        "next" => {
            let _ = cmd.arg("next").status();
        }
        "prev" => {
            let _ = cmd.arg("previous").status();
        }
        "seek" => {
            if let Some(ms) = seek_ms {
                let secs = format!("{:.2}", ms as f64 / 1000.0);
                let _ = cmd.args(["position", &secs]).status();
            }
        }
        _ => {}
    }
    std::thread::sleep(std::time::Duration::from_millis(80));
    get_media_info()
}

pub fn sample_audio_levels() -> Option<[f32; 4]> {
    None
}

pub fn stop_audio_meter() {}

use crate::platform::common::{
    base64_encode, classify_file, percent_encode_path, read_image_file_as_data_url,
};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

static TEMP_SEQ: AtomicU64 = AtomicU64::new(0);

fn unique_temp_png(prefix: &str) -> PathBuf {
    let seq = TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    std::env::temp_dir().join(format!("{prefix}_{}_{}_{}.png", std::process::id(), seq, nanos))
}

fn convert_image_to_png_thumb(src: &Path, tmp: &Path) -> bool {
    let try_im = |bin: &str| -> bool {
        Command::new(bin)
            .arg(src)
            .args(["-thumbnail", "64x64>"])
            .arg(tmp)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .map(|s| s.success())
            .unwrap_or(false)
            && tmp.exists()
    };
    try_im("magick") || try_im("convert")
}

fn read_tmp_png_as_data_url(tmp: &Path) -> Option<String> {
    if !tmp.exists() {
        return None;
    }
    let bytes = fs::read(tmp).ok()?;
    if bytes.is_empty() || bytes.len() > 200_000 {
        return None;
    }
    Some(format!("data:image/png;base64,{}", base64_encode(&bytes)))
}

fn extract_icon_file_data_url(icon_path: &Path) -> Option<String> {
    let ext = icon_path
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default();

    if ext == "svg" {
        return read_image_file_as_data_url(icon_path, 512_000);
    }
    if ext == "xpm" {
        let tmp = unique_temp_png("pyra_icon");
        let ok = convert_image_to_png_thumb(icon_path, &tmp);
        let data = if ok { read_tmp_png_as_data_url(&tmp) } else { None };
        let _ = fs::remove_file(&tmp);
        return data;
    }
    // Prefer direct read for compact PNG/JPG/WebP icons; downscale oversized images via ImageMagick.
    if let Some(direct) = read_image_file_as_data_url(icon_path, 512_000) {
        return Some(direct);
    }
    let tmp = unique_temp_png("pyra_icon");
    let ok = convert_image_to_png_thumb(icon_path, &tmp);
    let data = if ok { read_tmp_png_as_data_url(&tmp) } else { None };
    let _ = fs::remove_file(&tmp);
    data
}

/// Extract a real desktop icon (`.desktop` `Icon=`) or compact 64×64 PNG thumbnail on Linux.
pub fn extract_thumbnail(path: &Path) -> Option<String> {
    let ext = path
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default();

    if ext == "desktop" {
        let icon_name = super::windows_ctl::read_desktop_entry_icon(path)?;
        let icon_file = super::windows_ctl::resolve_icon_path(&icon_name)?;
        return extract_icon_file_data_url(&icon_file);
    }

    let (cat, _) = classify_file(path);
    let tmp = unique_temp_png("pyra_thumb");

    let generated = if cat == "video" {
        Command::new("ffmpegthumbnailer")
            .args(["-s", "64", "-i"])
            .arg(path)
            .arg("-o")
            .arg(&tmp)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .map(|s| s.success())
            .unwrap_or(false)
            || Command::new("ffmpeg")
                .args(["-y", "-i"])
                .arg(path)
                .args(["-frames:v", "1", "-vf", "scale=64:-1"])
                .arg(&tmp)
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()
                .map(|s| s.success())
                .unwrap_or(false)
    } else if cat == "image" {
        convert_image_to_png_thumb(path, &tmp)
    } else {
        false
    };

    let result = if generated {
        read_tmp_png_as_data_url(&tmp)
    } else {
        None
    };
    let _ = fs::remove_file(&tmp);

    result.or_else(|| read_image_file_as_data_url(path, 512_000))
}

/// Copy a file URI to the Linux clipboard (`text/uri-list`) on Wayland (`wl-copy`) or X11 (`xclip`).
pub fn copy_file_to_clipboard(path: &str) -> bool {
    let encoded_path = percent_encode_path(path);
    let uri = format!("file://{encoded_path}\r\n");

    let try_pipe = |bin: &str, args: &[&str]| -> bool {
        if let Ok(mut child) = Command::new(bin)
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
        {
            if let Some(ref mut stdin) = child.stdin {
                let _ = stdin.write_all(uri.as_bytes());
            }
            return child.wait().map(|s| s.success()).unwrap_or(false);
        }
        false
    };

    if std::env::var("WAYLAND_DISPLAY").is_ok()
        && try_pipe("wl-copy", &["--type", "text/uri-list"])
    {
        return true;
    }
    try_pipe("xclip", &["-selection", "clipboard", "-t", "text/uri-list"])
}

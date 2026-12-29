use crate::platform::common::{base64_encode, classify_file, read_image_file_as_data_url};
use std::fs;
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

/// Extract a compact 64×64 PNG thumbnail on Linux using `ffmpegthumbnailer`, `ffmpeg`, `convert`,
/// or direct read for small image files.
pub fn extract_thumbnail(path: &Path) -> Option<String> {
    let (cat, _) = classify_file(path);
    let tmp = std::env::temp_dir().join(format!("pyra_thumb_{}.png", std::process::id()));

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
        Command::new("convert")
            .arg(path)
            .args(["-thumbnail", "64x64>"])
            .arg(&tmp)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .map(|s| s.success())
            .unwrap_or(false)
    } else {
        false
    };

    let mut result = None;
    if generated && tmp.exists() {
        if let Ok(bytes) = fs::read(&tmp) {
            if !bytes.is_empty() && bytes.len() <= 200_000 {
                result = Some(format!("data:image/png;base64,{}", base64_encode(&bytes)));
            }
        }
    }
    let _ = fs::remove_file(&tmp);

    result.or_else(|| read_image_file_as_data_url(path, 250_000))
}

/// Copy a file URI to the Linux clipboard (`text/uri-list`) on Wayland (`wl-copy`) or X11 (`xclip`).
pub fn copy_file_to_clipboard(path: &str) -> bool {
    let encoded_path = path.replace(' ', "%20");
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

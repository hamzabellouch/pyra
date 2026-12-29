use crate::platform::common::{base64_encode, read_image_file_as_data_url};
use std::fs;
use std::path::Path;
use std::process::Command;

/// Extract a 64×64 PNG thumbnail using macOS QuickLook (`qlmanage`), or read small images directly.
pub fn extract_thumbnail(path: &Path) -> Option<String> {
    let tmp_dir = std::env::temp_dir().join(format!("pyra_ql_{}", std::process::id()));
    let _ = fs::create_dir_all(&tmp_dir);

    let status = Command::new("qlmanage")
        .args(["-t", "-s", "64", "-o"])
        .arg(&tmp_dir)
        .arg(path)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .ok();

    let mut result = None;
    if status.map(|s| s.success()).unwrap_or(false) {
        if let Some(fname) = path.file_name() {
            let thumb_path = tmp_dir.join(format!("{}.png", fname.to_string_lossy()));
            if let Ok(bytes) = fs::read(&thumb_path) {
                if !bytes.is_empty() && bytes.len() <= 200_000 {
                    result = Some(format!("data:image/png;base64,{}", base64_encode(&bytes)));
                }
            }
        }
    }
    let _ = fs::remove_dir_all(&tmp_dir);

    result.or_else(|| read_image_file_as_data_url(path, 250_000))
}

/// Copy an actual file reference onto the macOS pasteboard so Cmd+V pastes the file in Finder/apps.
pub fn copy_file_to_clipboard(path: &str) -> bool {
    let escaped = path.replace('\\', "\\\\").replace('"', "\\\"");
    Command::new("osascript")
        .args([
            "-e",
            &format!("set the clipboard to (POSIX file \"{escaped}\")"),
        ])
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

use crate::platform::common::{base64_encode, read_image_file_as_data_url};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

static TEMP_SEQ: AtomicU64 = AtomicU64::new(0);

fn unique_temp_path(prefix: &str, ext: &str) -> PathBuf {
    let seq = TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    std::env::temp_dir().join(format!("{prefix}_{}_{}_{}{}", std::process::id(), seq, nanos, ext))
}

fn read_png_data_url(path: &Path) -> Option<String> {
    let bytes = fs::read(path).ok()?;
    if bytes.is_empty() || bytes.len() > 200_000 {
        return None;
    }
    Some(format!("data:image/png;base64,{}", base64_encode(&bytes)))
}

fn convert_with_sips(src: &Path, out_png: &Path) -> bool {
    Command::new("sips")
        .args(["-s", "format", "png", "-Z", "64"])
        .arg(src)
        .arg("--out")
        .arg(out_png)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
        && out_png.exists()
}

fn read_plist_key(plist: &Path, key: &str) -> Option<String> {
    let out = Command::new("plutil")
        .args(["-extract", key, "raw", "-o", "-"])
        .arg(plist)
        .stderr(Stdio::null())
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let val = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if val.is_empty() { None } else { Some(val) }
}

fn find_app_icns(app_path: &Path) -> Option<PathBuf> {
    let info_plist = app_path.join("Contents/Info.plist");
    let resources = app_path.join("Contents/Resources");
    if !resources.is_dir() {
        return None;
    }

    for key in ["CFBundleIconFile", "CFBundleIconName"] {
        if let Some(icon_name) = read_plist_key(&info_plist, key) {
            let direct = resources.join(&icon_name);
            if direct.is_file() {
                return Some(direct);
            }
            for ext in ["icns", "png"] {
                let cand = resources.join(format!("{icon_name}.{ext}"));
                if cand.is_file() {
                    return Some(cand);
                }
            }
        }
    }

    // Fallback: pick first `.icns` file in Contents/Resources/
    if let Ok(entries) = fs::read_dir(&resources) {
        for entry in entries.flatten() {
            let p = entry.path();
            if p.is_file()
                && p.extension()
                    .and_then(|e| e.to_str())
                    .map(|e| e.eq_ignore_ascii_case("icns"))
                    .unwrap_or(false)
            {
                return Some(p);
            }
        }
    }
    None
}

/// Extract a real macOS `.app` icon (`CFBundleIconFile` + `sips`), fast `sips` image thumbnail,
/// or 64×64 QuickLook (`qlmanage`) thumbnail for videos/PDFs/documents.
pub fn extract_thumbnail(path: &Path) -> Option<String> {
    let ext = path
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default();

    // 1) `.app` bundles: `qlmanage` does not render bundle icons reliably; convert `.icns` via `sips`.
    if ext == "app" && path.is_dir() {
        let icon_file = find_app_icns(path)?;
        let tmp_png = unique_temp_path("pyra_appicon", ".png");
        let ok = convert_with_sips(&icon_file, &tmp_png);
        let data = if ok { read_png_data_url(&tmp_png) } else { None };
        let _ = fs::remove_file(&tmp_png);
        return data;
    }

    // 2) Image files: `sips` is instant and handles large photos cleanly without `qlmanage`.
    if matches!(
        ext.as_str(),
        "png" | "jpg" | "jpeg" | "webp" | "gif" | "bmp" | "heic" | "tif" | "tiff"
    ) {
        let tmp_png = unique_temp_path("pyra_sips", ".png");
        let ok = convert_with_sips(path, &tmp_png);
        let data = if ok { read_png_data_url(&tmp_png) } else { None };
        let _ = fs::remove_file(&tmp_png);
        if data.is_some() {
            return data;
        }
    }

    // 3) Videos, PDFs, documents: macOS QuickLook thumbnail into a unique temp directory.
    let tmp_dir = unique_temp_path("pyra_ql", "");
    let _ = fs::create_dir_all(&tmp_dir);

    let status = Command::new("qlmanage")
        .args(["-t", "-s", "64", "-o"])
        .arg(&tmp_dir)
        .arg(path)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .ok();

    let mut result = None;
    if status.map(|s| s.success()).unwrap_or(false) {
        if let Some(fname) = path.file_name() {
            let thumb_path = tmp_dir.join(format!("{}.png", fname.to_string_lossy()));
            result = read_png_data_url(&thumb_path);
        }
    }
    let _ = fs::remove_dir_all(&tmp_dir);

    result.or_else(|| read_image_file_as_data_url(path, 512_000))
}

/// Copy an actual file reference onto the macOS pasteboard safely via `on run argv`
/// (immune to quotes, backslashes, newlines, and Unicode filenames).
pub fn copy_file_to_clipboard(path: &str) -> bool {
    if !Path::new(path).exists() {
        return false;
    }
    Command::new("osascript")
        .args([
            "-e",
            "on run argv",
            "-e",
            "set the clipboard to (POSIX file (item 1 of argv))",
            "-e",
            "end run",
            "--",
            path,
        ])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

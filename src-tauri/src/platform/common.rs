use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone)]
pub struct MonitorRect {
    pub index: usize,
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    pub is_primary: bool,
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct MediaInfo {
    pub active: bool,
    pub playing: bool,
    pub title: String,
    pub artist: String,
    pub app: String,
    pub position_ms: u64,
    pub duration_ms: u64,
    pub thumbnail: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ShelfItem {
    pub path: String,
    pub name: String,
    pub ext: String,
    /// "video" | "image" | "audio" | "doc" | "folder" | "file"
    pub category: String,
    pub size_bytes: u64,
    #[serde(default)]
    pub thumbnail: Option<String>,
}

#[derive(Debug, Clone)]
pub struct ResolvedShortcut {
    pub name: String,
    pub target: String,
    pub args: String,
    pub working_dir: String,
    pub kind: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct OcrResult {
    pub ok: bool,
    pub text: String,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TaskbarColor {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub is_light: bool,
}

/// Resolve where persistent app files (`config.json`, `shelf.json`, `cache/`) are stored.
/// - Windows: `%APPDATA%\com.pyra.app` (clean single-exe folder, safe across updates & Program Files).
///   On first run, copies any legacy files found next to `Pyra.exe` without deleting them.
/// - macOS/Linux: next to the executable when writable; falls back to the standard
///   per-user config dir when running inside a read-only `.app` bundle or AppImage mount.
pub fn app_data_dir() -> PathBuf {
    static APP_DATA_DIR: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
    APP_DATA_DIR.get_or_init(resolve_app_data_dir).clone()
}

fn resolve_app_data_dir() -> PathBuf {
    #[cfg(target_os = "windows")]
    {
        let dir = windows_app_data_dir();
        let _ = fs::create_dir_all(&dir);
        if let Ok(exe) = std::env::current_exe() {
            if let Some(exe_dir) = exe.parent() {
                migrate_legacy_data_from(exe_dir, &dir);
            }
        }
        return dir;
    }

    #[cfg(not(target_os = "windows"))]
    {
        if let Ok(exe) = std::env::current_exe() {
            if let Some(dir) = exe.parent() {
                let dir_str = dir.to_string_lossy();
                let in_readonly_bundle = dir_str.contains(".app/Contents/MacOS")
                    || dir_str.starts_with("/tmp/.mount_")
                    || dir_str.starts_with("/usr/")
                    || dir_str.starts_with("/opt/");
                if !in_readonly_bundle && is_dir_writable(dir) {
                    return dir.to_path_buf();
                }
            }
        }

        #[cfg(target_os = "macos")]
        if let Ok(home) = std::env::var("HOME") {
            let p = PathBuf::from(home)
                .join("Library")
                .join("Application Support")
                .join("com.pyra.app");
            let _ = fs::create_dir_all(&p);
            return p;
        }

        #[cfg(target_os = "linux")]
        {
            if let Ok(xdg) = std::env::var("XDG_CONFIG_HOME") {
                if !xdg.trim().is_empty() {
                    let p = PathBuf::from(xdg).join("pyra");
                    let _ = fs::create_dir_all(&p);
                    return p;
                }
            }
            if let Ok(home) = std::env::var("HOME") {
                let p = PathBuf::from(home).join(".config").join("pyra");
                let _ = fs::create_dir_all(&p);
                return p;
            }
        }

        PathBuf::from(".")
    }
}

#[cfg(target_os = "windows")]
fn windows_app_data_dir() -> PathBuf {
    for var in ["APPDATA", "LOCALAPPDATA"] {
        if let Ok(val) = std::env::var(var) {
            let trimmed = val.trim();
            if !trimmed.is_empty() {
                return PathBuf::from(trimmed).join("com.pyra.app");
            }
        }
    }
    if let Ok(profile) = std::env::var("USERPROFILE") {
        let trimmed = profile.trim();
        if !trimmed.is_empty() {
            return PathBuf::from(trimmed)
                .join("AppData")
                .join("Roaming")
                .join("com.pyra.app");
        }
    }
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.to_path_buf()))
        .unwrap_or_else(|| PathBuf::from("."))
}

/// Non-destructively copy legacy portable files (`config.json`, `shelf.json`, `cache/*`)
/// from `legacy_dir` (next to `Pyra.exe`) into `target_dir` on first run only.
#[cfg(any(target_os = "windows", test))]
fn migrate_legacy_data_from(legacy_dir: &Path, target_dir: &Path) {
    if legacy_dir == target_dir
        || target_dir.join("config.json").exists()
        || target_dir.join("shelf.json").exists()
    {
        return;
    }

    for fname in ["config.json", "shelf.json"] {
        let src = legacy_dir.join(fname);
        let dst = target_dir.join(fname);
        if src.is_file() && !dst.exists() {
            let _ = fs::copy(&src, &dst);
        }
    }

    let legacy_cache = legacy_dir.join("cache");
    if legacy_cache.is_dir() {
        let target_cache = target_dir.join("cache");
        if let Ok(entries) = fs::read_dir(&legacy_cache) {
            for entry in entries.flatten() {
                let name = entry.file_name();
                if name.to_string_lossy().starts_with('.') {
                    continue;
                }
                let src = entry.path();
                if !src.is_file() {
                    continue;
                }
                let dst = target_cache.join(&name);
                if !dst.exists() {
                    let _ = fs::create_dir_all(&target_cache);
                    let _ = fs::copy(&src, &dst);
                }
            }
        }
    }
}

#[cfg(not(target_os = "windows"))]
fn is_dir_writable(dir: &Path) -> bool {
    let probe = dir.join(".pyra-write-probe");
    match fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&probe)
    {
        Ok(_) => {
            let _ = fs::remove_file(&probe);
            true
        }
        Err(_) => false,
    }
}

pub fn shelf_path() -> PathBuf {
    app_data_dir().join("shelf.json")
}

pub fn load_shelf() -> Vec<ShelfItem> {
    let p = shelf_path();
    if let Ok(raw) = fs::read_to_string(&p) {
        if let Ok(items) = serde_json::from_str::<Vec<ShelfItem>>(&raw) {
            return items
                .into_iter()
                .filter(|it| Path::new(&it.path).exists())
                .collect();
        }
    }
    Vec::new()
}

/// Atomically write text data to disk (write sibling temp file + sync + rename)
/// so crashes or power loss on a portable USB drive cannot truncate/corrupt JSON files.
pub fn write_file_atomic(path: &Path, content: &str) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            let _ = fs::create_dir_all(parent);
        }
    }
    let file_name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| "data".into());
    let tmp_path = path.with_file_name(format!(".{file_name}.tmp.{}", std::process::id()));
    let write_res = (|| -> std::io::Result<()> {
        use std::io::Write;
        let mut f = fs::File::create(&tmp_path)?;
        f.write_all(content.as_bytes())?;
        f.sync_all()?;
        Ok(())
    })();
    if let Err(e) = write_res {
        let _ = fs::remove_file(&tmp_path);
        return Err(e.to_string());
    }
    if let Err(e) = fs::rename(&tmp_path, path) {
        let _ = fs::remove_file(&tmp_path);
        return Err(e.to_string());
    }
    Ok(())
}

pub fn save_shelf(items: &[ShelfItem]) {
    let p = shelf_path();
    if let Ok(json) = serde_json::to_string_pretty(items) {
        let _ = write_file_atomic(&p, &json);
    }
}

pub fn classify_file(path: &Path) -> (String, String) {
    if path.is_dir() {
        return ("folder".into(), "DIR".into());
    }
    let ext = path
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    let label = if ext.is_empty() {
        "FILE".into()
    } else {
        ext.to_uppercase().chars().take(5).collect()
    };
    let cat = match ext.as_str() {
        "mp4" | "mkv" | "mov" | "avi" | "webm" | "wmv" | "flv" | "m4v" | "mpg" | "mpeg" => "video",
        "png" | "jpg" | "jpeg" | "webp" | "gif" | "bmp" | "svg" | "ico" | "tif" | "tiff"
        | "heic" => "image",
        "mp3" | "wav" | "m4a" | "flac" | "ogg" | "aac" | "opus" | "wma" => "audio",
        "pdf" | "doc" | "docx" | "xls" | "xlsx" | "ppt" | "pptx" | "txt" | "md" | "csv" => "doc",
        _ => "file",
    };
    (cat.into(), label)
}

pub fn clean_app_id(raw: &str) -> String {
    let lower = raw.to_lowercase();
    if lower.contains("chrome") {
        "Chrome".into()
    } else if lower.contains("msedge") || lower.contains("edge") {
        "Edge".into()
    } else if lower.contains("firefox") {
        "Firefox".into()
    } else if lower.contains("brave") {
        "Brave".into()
    } else if lower.contains("safari") {
        "Safari".into()
    } else if lower.contains("opera") {
        "Opera".into()
    } else if lower.contains("spotify") {
        "Spotify".into()
    } else if lower.contains("apple.music") || lower == "music" {
        "Music".into()
    } else if lower.contains("vlc") {
        "VLC".into()
    } else if lower.contains("mpv") {
        "MPV".into()
    } else if lower.contains("zune") || lower.contains("mediaplayer") {
        "Media Player".into()
    } else if lower.contains("telegram") {
        "Telegram".into()
    } else if lower.contains("discord") {
        "Discord".into()
    } else {
        raw.split(['!', '.', '\\', '/'])
            .next()
            .unwrap_or("Media")
            .trim()
            .to_string()
    }
}

pub fn base64_encode(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity((input.len() + 2) / 3 * 4);
    for chunk in input.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = if chunk.len() > 1 { chunk[1] as u32 } else { 0 };
        let b2 = if chunk.len() > 2 { chunk[2] as u32 } else { 0 };
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((n >> 18) & 63) as usize] as char);
        out.push(TABLE[((n >> 12) & 63) as usize] as char);
        if chunk.len() > 1 {
            out.push(TABLE[((n >> 6) & 63) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(TABLE[(n & 63) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

pub fn base64_decode(input: &str) -> Option<Vec<u8>> {
    fn val(b: u8) -> Option<u8> {
        match b {
            b'A'..=b'Z' => Some(b - b'A'),
            b'a'..=b'z' => Some(b - b'a' + 26),
            b'0'..=b'9' => Some(b - b'0' + 52),
            b'+' => Some(62),
            b'/' => Some(63),
            _ => None,
        }
    }
    let bytes: Vec<u8> = input
        .bytes()
        .filter(|b| !b.is_ascii_whitespace())
        .collect();
    if bytes.len() % 4 != 0 {
        return None;
    }
    let mut out = Vec::with_capacity(bytes.len() / 4 * 3);
    for chunk in bytes.chunks_exact(4) {
        let a = val(chunk[0])?;
        let b = val(chunk[1])?;
        let c = if chunk[2] == b'=' { 0 } else { val(chunk[2])? };
        let d = if chunk[3] == b'=' { 0 } else { val(chunk[3])? };
        out.push((a << 2) | (b >> 4));
        if chunk[2] != b'=' {
            out.push((b << 4) | (c >> 2));
        }
        if chunk[3] != b'=' {
            out.push((c << 6) | d);
        }
    }
    Some(out)
}

pub fn cache_dir() -> PathBuf {
    let dir = app_data_dir().join("cache");
    let _ = fs::create_dir_all(&dir);
    dir
}

pub fn cache_url_prefix() -> &'static str {
    if cfg!(target_os = "windows") {
        "http://pyra-cache.localhost/"
    } else {
        "pyra-cache://localhost/"
    }
}

fn fnv1a_64(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf29ce484222325;
    for &b in bytes {
        hash ^= b as u64;
        hash = hash.wrapping_mul(0x100000001b3);
    }
    hash
}

/// Write binary icon/thumbnail bytes to `cache/<hash>.<ext>` and return a portable `"cache:<file>"` ref.
pub fn store_cached_image_bytes(bytes: &[u8], ext: &str) -> Option<String> {
    if bytes.is_empty() {
        return None;
    }
    let clean_ext = match ext {
        "png" | "jpg" | "webp" | "gif" | "svg" => ext,
        _ => "png",
    };
    let hash = fnv1a_64(bytes);
    let fname = format!("{hash:016x}.{clean_ext}");
    let path = cache_dir().join(&fname);
    if !path.exists() {
        let tmp = cache_dir().join(format!(".{fname}.tmp.{}", std::process::id()));
        if fs::write(&tmp, bytes).is_ok() {
            if fs::rename(&tmp, &path).is_err() {
                let _ = fs::remove_file(&tmp);
                return None;
            }
        } else {
            let _ = fs::remove_file(&tmp);
            return None;
        }
    }
    Some(format!("cache:{fname}"))
}

/// Migrate any inline `data:image/...;base64,...` URL (including legacy BMPs!) into a cached file ref.
pub fn migrate_data_url_to_cache(data_url: &str) -> Option<String> {
    if data_url.starts_with("cache:") {
        return None;
    }
    if let Some(png_url) = compress_legacy_bmp_data_url(data_url) {
        if let Some(b64) = png_url.strip_prefix("data:image/png;base64,") {
            let bytes = base64_decode(b64)?;
            return store_cached_image_bytes(&bytes, "png");
        }
    }
    let (prefix, b64) = data_url.split_once(";base64,")?;
    let ext = match prefix {
        "data:image/png" => "png",
        "data:image/jpeg" | "data:image/jpg" => "jpg",
        "data:image/webp" => "webp",
        "data:image/gif" => "gif",
        "data:image/svg+xml" => "svg",
        _ => return None,
    };
    let bytes = base64_decode(b64)?;
    store_cached_image_bytes(&bytes, ext)
}

/// Remove unreferenced files from `cache/` so stale icons/thumbnails never pile up on disk.
pub fn gc_image_cache<'a>(keep_refs: impl IntoIterator<Item = &'a str>) {
    let mut keep = std::collections::HashSet::new();
    for r in keep_refs {
        if let Some(fname) = r.strip_prefix("cache:") {
            keep.insert(fname.to_string());
        }
    }
    let dir = cache_dir();
    if let Ok(entries) = fs::read_dir(dir) {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            if name.starts_with('.') {
                continue;
            }
            if !keep.contains(&name) {
                let _ = fs::remove_file(entry.path());
            }
        }
    }
}

pub fn is_valid_cache_filename(name: &str) -> bool {
    let Some((stem, ext)) = name.split_once('.') else {
        return false;
    };
    !stem.is_empty()
        && stem.len() <= 32
        && stem.chars().all(|c| c.is_ascii_hexdigit())
        && matches!(ext, "png" | "jpg" | "webp" | "gif" | "svg")
}

pub fn encode_bgra_as_png_bytes(w: u32, h: u32, bgra: &[u8]) -> Option<Vec<u8>> {
    if w == 0 || h == 0 || bgra.len() < (w as usize) * (h as usize) * 4 {
        return None;
    }
    let mut rgba = Vec::with_capacity((w as usize) * (h as usize) * 4);
    for px in bgra.chunks_exact(4).take((w as usize) * (h as usize)) {
        rgba.push(px[2]); // R
        rgba.push(px[1]); // G
        rgba.push(px[0]); // B
        rgba.push(px[3]); // A
    }

    let mut out = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut out, w, h);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        encoder.set_compression(png::Compression::Fast);
        let mut writer = encoder.write_header().ok()?;
        writer.write_image_data(&rgba).ok()?;
    }
    Some(out)
}

pub fn encode_bgra_as_png_data_url(w: u32, h: u32, bgra: &[u8]) -> Option<String> {
    let out = encode_bgra_as_png_bytes(w, h, bgra)?;
    Some(format!("data:image/png;base64,{}", base64_encode(&out)))
}

/// Downscale a 32-bit BGRA image with simple box averaging to at most `max_dim`.
pub fn downscale_bgra(w: u32, h: u32, src: &[u8], max_dim: u32) -> (u32, u32, Vec<u8>) {
    if w <= max_dim && h <= max_dim {
        return (w, h, src.to_vec());
    }
    let scale = (max_dim as f32 / w.max(h) as f32).min(1.0);
    let nw = ((w as f32 * scale).round() as u32).max(1);
    let nh = ((h as f32 * scale).round() as u32).max(1);
    let mut dst = vec![0u8; (nw * nh * 4) as usize];
    for y in 0..nh {
        let y0 = (y as u64 * h as u64 / nh as u64) as u32;
        let y1 = (((y + 1) as u64 * h as u64 / nh as u64) as u32)
            .max(y0 + 1)
            .min(h);
        for x in 0..nw {
            let x0 = (x as u64 * w as u64 / nw as u64) as u32;
            let x1 = (((x + 1) as u64 * w as u64 / nw as u64) as u32)
                .max(x0 + 1)
                .min(w);
            let mut sum = [0u32; 4];
            let mut count = 0u32;
            for sy in y0..y1 {
                for sx in x0..x1 {
                    let i = ((sy * w + sx) * 4) as usize;
                    for c in 0..4 {
                        sum[c] += src[i + c] as u32;
                    }
                    count += 1;
                }
            }
            let di = ((y * nw + x) * 4) as usize;
            if count > 0 {
                for c in 0..4 {
                    dst[di + c] = (sum[c] / count) as u8;
                }
            }
        }
    }
    (nw, nh, dst)
}

/// Migrate legacy uncompressed BMP data URLs (saved by older builds) into compact 64×64 PNG data URLs.
pub fn compress_legacy_bmp_data_url(data_url: &str) -> Option<String> {
    let b64 = data_url.strip_prefix("data:image/bmp;base64,")?;
    let bmp = base64_decode(b64)?;
    if bmp.len() < 54 || &bmp[0..2] != b"BM" {
        return None;
    }
    let data_offset = u32::from_le_bytes(bmp[10..14].try_into().ok()?) as usize;
    let w_i32 = i32::from_le_bytes(bmp[18..22].try_into().ok()?);
    let h_i32 = i32::from_le_bytes(bmp[22..26].try_into().ok()?);
    let bpp = u16::from_le_bytes(bmp[28..30].try_into().ok()?);
    if w_i32 <= 0 || h_i32 == 0 || bpp != 32 {
        return None;
    }
    let w = w_i32 as u32;
    let h = h_i32.unsigned_abs();
    let expected = (w as usize).checked_mul(h as usize)?.checked_mul(4)?;
    if bmp.len() < data_offset.checked_add(expected)? {
        return None;
    }
    let mut pixels = bmp[data_offset..data_offset + expected].to_vec();
    if h_i32 > 0 {
        let row = (w as usize) * 4;
        for y in 0..(h as usize / 2) {
            let top = y * row;
            let bot = (h as usize - 1 - y) * row;
            for x in 0..row {
                pixels.swap(top + x, bot + x);
            }
        }
    }
    let (nw, nh, scaled) = downscale_bgra(w, h, &pixels, 64);
    encode_bgra_as_png_data_url(nw, nh, &scaled)
}

pub fn build_shelf_item(path: &Path) -> Option<ShelfItem> {
    if !path.exists() {
        return None;
    }
    let name = path
        .file_name()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| path.to_string_lossy().to_string());
    let (category, ext) = classify_file(path);
    let size_bytes = fs::metadata(path).map(|m| m.len()).unwrap_or(0);
    let thumbnail = super::extract_thumbnail(path).map(|raw| {
        migrate_data_url_to_cache(&raw).unwrap_or(raw)
    });

    Some(ShelfItem {
        path: path.to_string_lossy().to_string(),
        name,
        ext,
        category,
        size_bytes,
        thumbnail,
    })
}

#[allow(dead_code)]
pub fn same_path(a: &str, b: &str) -> bool {
    if cfg!(target_os = "windows") {
        a.eq_ignore_ascii_case(b)
    } else {
        a == b
    }
}

#[allow(dead_code)]
pub fn percent_encode_path(path: &str) -> String {
    let mut out = String::with_capacity(path.len());
    for b in path.bytes() {
        let safe = b.is_ascii_alphanumeric()
            || matches!(b, b'/' | b'-' | b'.' | b'_' | b'~' | b':' | b'@');
        if safe {
            out.push(b as char);
        } else {
            out.push('%');
            const HEX: &[u8; 16] = b"0123456789ABCDEF";
            out.push(HEX[(b >> 4) as usize] as char);
            out.push(HEX[(b & 0x0f) as usize] as char);
        }
    }
    out
}

#[allow(dead_code)]
pub fn percent_decode_str(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let (Some(hi), Some(lo)) = (hex_val(bytes[i + 1]), hex_val(bytes[i + 2])) {
                out.push((hi << 4) | lo);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).to_string()
}

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

/// Convert a small image file on disk directly into a data URL (used by macOS/Linux fallbacks).
#[cfg(not(target_os = "windows"))]
pub fn read_image_file_as_data_url(path: &Path, max_bytes: u64) -> Option<String> {
    let meta = fs::metadata(path).ok()?;
    if meta.len() == 0 || meta.len() > max_bytes {
        return None;
    }
    let ext = path
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    let mime = match ext.as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        "gif" => "image/gif",
        "svg" => "image/svg+xml",
        _ => return None,
    };
    let bytes = fs::read(path).ok()?;
    Some(format!("data:{mime};base64,{}", base64_encode(&bytes)))
}

#[cfg(test)]
mod tests {
    use super::migrate_legacy_data_from;
    use std::fs;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn migrates_legacy_files_once_without_deleting_source() {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let base = std::env::temp_dir().join(format!("pyra_migrate_test_{nanos}"));
        let legacy = base.join("legacy");
        let target = base.join("target");
        fs::create_dir_all(legacy.join("cache")).unwrap();
        fs::create_dir_all(&target).unwrap();

        fs::write(legacy.join("config.json"), r#"{"language":"ar"}"#).unwrap();
        fs::write(legacy.join("shelf.json"), "[]").unwrap();
        fs::write(legacy.join("cache").join("abc123.png"), b"pngdata").unwrap();
        fs::write(legacy.join("cache").join(".tmp.part"), b"skip").unwrap();

        migrate_legacy_data_from(&legacy, &target);

        assert_eq!(
            fs::read_to_string(target.join("config.json")).unwrap(),
            r#"{"language":"ar"}"#
        );
        assert_eq!(fs::read_to_string(target.join("shelf.json")).unwrap(), "[]");
        assert_eq!(
            fs::read(target.join("cache").join("abc123.png")).unwrap(),
            b"pngdata"
        );
        assert!(!target.join("cache").join(".tmp.part").exists());
        assert!(legacy.join("config.json").is_file());

        // Subsequent runs must not overwrite target or re-copy deleted cache files
        fs::remove_file(target.join("cache").join("abc123.png")).unwrap();
        fs::write(target.join("config.json"), r#"{"language":"en"}"#).unwrap();
        migrate_legacy_data_from(&legacy, &target);
        assert_eq!(
            fs::read_to_string(target.join("config.json")).unwrap(),
            r#"{"language":"en"}"#
        );
        assert!(!target.join("cache").join("abc123.png").exists());

        let _ = fs::remove_dir_all(&base);
    }
}

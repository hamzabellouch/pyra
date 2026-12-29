use crate::platform::common::ResolvedShortcut;
use std::fs;
use std::path::Path;
use std::process::Command;

pub fn open_target(target: &str) {
    open_target_ex(target, "", "");
}

/// Launch a URL, `.app` bundle, folder, file, or executable on macOS.
pub fn open_target_ex(target: &str, args: &str, working_dir: &str) {
    let trimmed = target.trim();
    if trimmed.is_empty() {
        return;
    }

    if trimmed.starts_with("http://") || trimmed.starts_with("https://") || trimmed.ends_with(".app")
    {
        let mut cmd = Command::new("open");
        if trimmed.ends_with(".app") {
            cmd.arg("-a").arg(trimmed);
            if !args.trim().is_empty() {
                cmd.arg("--args");
                for part in args.split_whitespace() {
                    cmd.arg(part);
                }
            }
        } else {
            cmd.arg(trimmed);
        }
        let _ = cmd.spawn();
        return;
    }

    let p = Path::new(trimmed);
    if !args.trim().is_empty() && p.is_file() {
        let mut cmd = Command::new(trimmed);
        for part in args.split_whitespace() {
            cmd.arg(part);
        }
        if !working_dir.trim().is_empty() {
            cmd.current_dir(working_dir.trim());
        }
        if cmd.spawn().is_ok() {
            return;
        }
    }

    let _ = Command::new("open").arg(trimmed).spawn();
}

/// Native macOS file or folder picker via AppleScript.
pub fn pick_local_path(pick_folder: bool) -> Option<String> {
    let script = if pick_folder {
        "POSIX path of (choose folder)"
    } else {
        "POSIX path of (choose file)"
    };
    let out = Command::new("osascript").args(["-e", script]).output().ok()?;
    if !out.status.success() {
        return None;
    }
    let path = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if path.is_empty() {
        None
    } else {
        Some(path)
    }
}

/// Parse a macOS `.webloc` internet shortcut XML plist file.
fn parse_webloc(path: &Path) -> Option<String> {
    let content = fs::read_to_string(path).ok()?;
    let start = content.find("<string>")? + "<string>".len();
    let end = content[start..].find("</string>")? + start;
    let url = content[start..end].trim();
    if url.is_empty() {
        None
    } else {
        Some(url.to_string())
    }
}

/// Resolve any dropped macOS item (`.app`, `.webloc`, folder, binary, or file).
pub fn resolve_dropped_path(path: &Path) -> Option<ResolvedShortcut> {
    let raw_str = path.to_string_lossy().to_string();
    let stem = path
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .filter(|s| !s.is_empty())
        .or_else(|| path.file_name().map(|s| s.to_string_lossy().to_string()))
        .unwrap_or_else(|| raw_str.clone());

    let ext = path
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default();

    if ext == "app" {
        return Some(ResolvedShortcut {
            name: stem,
            target: raw_str,
            args: String::new(),
            working_dir: String::new(),
            kind: "app".into(),
        });
    }

    if path.is_dir() {
        let name = path
            .file_name()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or(stem);
        return Some(ResolvedShortcut {
            name,
            target: raw_str,
            args: String::new(),
            working_dir: String::new(),
            kind: "folder".into(),
        });
    }

    if ext == "webloc" {
        if let Some(url) = parse_webloc(path) {
            return Some(ResolvedShortcut {
                name: stem,
                target: url,
                args: String::new(),
                working_dir: String::new(),
                kind: "url".into(),
            });
        }
    }

    if path.exists() {
        return Some(ResolvedShortcut {
            name: stem,
            target: raw_str,
            args: String::new(),
            working_dir: String::new(),
            kind: "app".into(),
        });
    }

    None
}

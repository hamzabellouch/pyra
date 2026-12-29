use crate::platform::common::ResolvedShortcut;
use std::fs;
use std::path::Path;
use std::process::Command;

pub fn open_target(target: &str) {
    open_target_ex(target, "", "");
}

/// Launch a URL, folder, `.desktop` app, or executable with optional CLI arguments and working directory.
pub fn open_target_ex(target: &str, args: &str, working_dir: &str) {
    let trimmed = target.trim();
    if trimmed.is_empty() {
        return;
    }

    if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
        let _ = Command::new("xdg-open").arg(trimmed).spawn();
        return;
    }

    let p = Path::new(trimmed);
    if p.is_dir() {
        let _ = Command::new("xdg-open").arg(trimmed).spawn();
        return;
    }

    if !args.trim().is_empty() || !working_dir.trim().is_empty() {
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

    // Try direct launch for executables/AppImages, fall back to xdg-open
    if p.is_file() && Command::new(trimmed).spawn().is_ok() {
        return;
    }
    let _ = Command::new("xdg-open").arg(trimmed).spawn();
}

/// Native Linux file/folder picker using `zenity`, `kdialog`, or `yad`.
pub fn pick_local_path(pick_folder: bool) -> Option<String> {
    let try_dialog = |bin: &str, args: &[&str]| -> Option<String> {
        let out = Command::new(bin).args(args).output().ok()?;
        if !out.status.success() {
            return None;
        }
        let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
        if s.is_empty() { None } else { Some(s) }
    };

    if pick_folder {
        try_dialog("zenity", &["--file-selection", "--directory"])
            .or_else(|| try_dialog("kdialog", &["--getexistingdirectory", "."]))
            .or_else(|| try_dialog("yad", &["--file", "--directory"]))
    } else {
        try_dialog("zenity", &["--file-selection"])
            .or_else(|| try_dialog("kdialog", &["--getopenfilename", "."]))
            .or_else(|| try_dialog("yad", &["--file"]))
    }
}

/// Parse a freedesktop `.desktop` shortcut entry (equivalent to Windows `.lnk` / `.url`).
fn parse_desktop_file(path: &Path) -> Option<ResolvedShortcut> {
    let content = fs::read_to_string(path).ok()?;
    let mut in_entry = false;
    let mut name = String::new();
    let mut exec_line = String::new();
    let mut url = String::new();
    let mut working_dir = String::new();
    let mut entry_type = String::new();

    for raw in content.lines() {
        let line = raw.trim();
        if line.starts_with('[') && line.ends_with(']') {
            in_entry = line == "[Desktop Entry]";
            continue;
        }
        if !in_entry || line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some(v) = line.strip_prefix("Name=") {
            if name.is_empty() {
                name = v.trim().to_string();
            }
        } else if let Some(v) = line.strip_prefix("Exec=") {
            exec_line = v.trim().to_string();
        } else if let Some(v) = line.strip_prefix("URL=") {
            url = v.trim().to_string();
        } else if let Some(v) = line.strip_prefix("Path=") {
            working_dir = v.trim().to_string();
        } else if let Some(v) = line.strip_prefix("Type=") {
            entry_type = v.trim().to_string();
        }
    }

    let fallback_name = path
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_default();
    if name.is_empty() {
        name = fallback_name;
    }

    if entry_type.eq_ignore_ascii_case("Link") && !url.is_empty() {
        return Some(ResolvedShortcut {
            name,
            target: url,
            args: String::new(),
            working_dir: String::new(),
            kind: "url".into(),
        });
    }

    if !exec_line.is_empty() {
        // Strip freedesktop field codes (%f, %F, %u, %U, %i, %c, %k, etc.)
        let cleaned_tokens: Vec<&str> = exec_line
            .split_whitespace()
            .filter(|t| !(t.starts_with('%') && t.len() == 2))
            .collect();
        if let Some((first, rest)) = cleaned_tokens.split_first() {
            let target = first.trim_matches('"').to_string();
            let args = rest.join(" ");
            return Some(ResolvedShortcut {
                name,
                target,
                args,
                working_dir,
                kind: "app".into(),
            });
        }
    }

    None
}

/// Resolve any dropped Linux item (`.desktop`, folder, AppImage, executable, or file).
pub fn resolve_dropped_path(path: &Path) -> Option<ResolvedShortcut> {
    let raw_str = path.to_string_lossy().to_string();
    let stem = path
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .filter(|s| !s.is_empty())
        .or_else(|| path.file_name().map(|s| s.to_string_lossy().to_string()))
        .unwrap_or_else(|| raw_str.clone());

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

    let ext = path
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default();

    if ext == "desktop" {
        if let Some(resolved) = parse_desktop_file(path) {
            return Some(resolved);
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

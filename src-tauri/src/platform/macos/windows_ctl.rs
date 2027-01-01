use crate::platform::common::{percent_decode_str, ResolvedShortcut};
use std::fs;
use std::path::Path;
use std::process::{Command, Stdio};

fn expand_home(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed == "~" {
        if let Ok(home) = std::env::var("HOME") {
            return home;
        }
    } else if let Some(rest) = trimmed.strip_prefix("~/") {
        if let Ok(home) = std::env::var("HOME") {
            return format!("{home}/{rest}");
        }
    }
    trimmed.to_string()
}

fn normalize_local_or_uri(raw: &str) -> String {
    let trimmed = raw.trim();
    if let Some(rest) = trimmed.strip_prefix("file://") {
        let path_part = rest.strip_prefix("localhost").unwrap_or(rest);
        percent_decode_str(path_part)
    } else {
        trimmed.to_string()
    }
}

fn split_shell_args(raw: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut cur = String::new();
    let mut in_token = false;
    let mut quote: Option<char> = None;
    let mut chars = raw.chars().peekable();

    while let Some(c) = chars.next() {
        match quote {
            Some('"') => match c {
                '"' => quote = None,
                '\\' => {
                    if let Some(next) = chars.next() {
                        cur.push(next);
                    }
                }
                _ => cur.push(c),
            },
            Some('\'') => {
                if c == '\'' {
                    quote = None;
                } else {
                    cur.push(c);
                }
            }
            None => match c {
                '"' | '\'' => {
                    quote = Some(c);
                    in_token = true;
                }
                '\\' => {
                    in_token = true;
                    if let Some(next) = chars.next() {
                        cur.push(next);
                    }
                }
                ch if ch.is_whitespace() => {
                    if in_token {
                        tokens.push(std::mem::take(&mut cur));
                        in_token = false;
                    }
                }
                _ => {
                    in_token = true;
                    cur.push(c);
                }
            },
            _ => {}
        }
    }
    if in_token {
        tokens.push(cur);
    }
    tokens
}

fn spawn_detached(cmd: &mut Command) -> bool {
    cmd.stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .is_ok()
}

pub fn open_target(target: &str) {
    open_target_ex(target, "", "");
}

/// Launch a URL, `.app` bundle, folder, file, or executable on macOS.
pub fn open_target_ex(target: &str, args: &str, working_dir: &str) {
    let trimmed = target.trim();
    if trimmed.is_empty() {
        return;
    }

    if trimmed.starts_with("http://")
        || trimmed.starts_with("https://")
        || trimmed.starts_with("mailto:")
    {
        let _ = spawn_detached(Command::new("open").arg(trimmed));
        return;
    }

    let decoded = normalize_local_or_uri(trimmed);
    let clean = decoded.trim_end_matches('/');
    let clean_lower = clean.to_lowercase();

    if clean_lower.ends_with(".app") {
        let mut cmd = Command::new("open");
        cmd.arg("-a").arg(clean);
        let parsed_args = split_shell_args(args);
        if !parsed_args.is_empty() {
            cmd.arg("--args").args(&parsed_args);
        }
        let wd = expand_home(working_dir);
        if !wd.is_empty() && Path::new(&wd).is_dir() {
            cmd.current_dir(wd);
        }
        if spawn_detached(&mut cmd) {
            return;
        }
        eprintln!("[Pyra] Failed to open app bundle: {clean}");
        return;
    }

    let p = Path::new(&decoded);
    let parsed_args = split_shell_args(args);
    if !parsed_args.is_empty() && p.is_file() {
        let mut cmd = Command::new(&decoded);
        cmd.args(&parsed_args);
        let wd = expand_home(working_dir);
        if !wd.is_empty() && Path::new(&wd).is_dir() {
            cmd.current_dir(wd);
        }
        if spawn_detached(&mut cmd) {
            return;
        }
    }

    if !spawn_detached(Command::new("open").arg(&decoded)) {
        eprintln!("[Pyra] Failed to open target: {decoded}");
    }
}

/// Native macOS file or folder picker via AppleScript (activated so it never opens behind windows).
pub fn pick_local_path(pick_folder: bool) -> Option<String> {
    let script = if pick_folder {
        "activate\nPOSIX path of (choose folder)"
    } else {
        "activate\nPOSIX path of (choose file)"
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

fn unescape_xml(raw: &str) -> String {
    raw.replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
}

/// Parse a macOS `.webloc` internet shortcut (handles BOTH binary `bplist00` and XML plists).
fn parse_webloc(path: &Path) -> Option<String> {
    if let Ok(out) = Command::new("plutil")
        .args(["-extract", "URL", "raw", "-o", "-"])
        .arg(path)
        .stderr(Stdio::null())
        .output()
    {
        if out.status.success() {
            let url = String::from_utf8_lossy(&out.stdout).trim().to_string();
            if !url.is_empty() {
                return Some(url);
            }
        }
    }

    // Fallback XML parser anchored to `<key>URL</key>`
    let content = fs::read_to_string(path).ok()?;
    let key_idx = content.find("<key>URL</key>")?;
    let after_key = &content[key_idx + "<key>URL</key>".len()..];
    let start = after_key.find("<string>")? + "<string>".len();
    let end = after_key[start..].find("</string>")? + start;
    let url = unescape_xml(after_key[start..end].trim());
    if url.is_empty() { None } else { Some(url) }
}

/// Resolve any dropped macOS item (`.app`, `.webloc`, folder, binary, or file).
pub fn resolve_dropped_path(path: &Path) -> Option<ResolvedShortcut> {
    let raw_input = path.to_string_lossy().to_string();
    let decoded = normalize_local_or_uri(&raw_input);
    let clean_path = Path::new(&decoded);

    let stem = clean_path
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .filter(|s| !s.is_empty())
        .or_else(|| clean_path.file_name().map(|s| s.to_string_lossy().to_string()))
        .unwrap_or_else(|| decoded.clone());

    let ext = clean_path
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default();

    if ext == "app" {
        let trimmed = decoded.trim_end_matches('/').to_string();
        return Some(ResolvedShortcut {
            name: stem,
            target: trimmed,
            args: String::new(),
            working_dir: String::new(),
            kind: "app".into(),
        });
    }

    if clean_path.is_dir() {
        let name = clean_path
            .file_name()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or(stem);
        return Some(ResolvedShortcut {
            name,
            target: decoded,
            args: String::new(),
            working_dir: String::new(),
            kind: "folder".into(),
        });
    }

    if ext == "webloc" {
        if let Some(url) = parse_webloc(clean_path) {
            return Some(ResolvedShortcut {
                name: stem,
                target: url,
                args: String::new(),
                working_dir: String::new(),
                kind: "url".into(),
            });
        }
    }

    if clean_path.exists() {
        return Some(ResolvedShortcut {
            name: stem,
            target: decoded,
            args: String::new(),
            working_dir: String::new(),
            kind: "app".into(),
        });
    }

    None
}

use crate::platform::common::{percent_decode_str, ResolvedShortcut};
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

struct DesktopEntryData {
    name: String,
    exec_tokens: Vec<String>,
    url: String,
    working_dir: String,
    entry_type: String,
    terminal: bool,
    icon: String,
}

pub(super) fn cmd_in_path(bin: &str) -> bool {
    let p = Path::new(bin);
    if p.components().count() > 1 {
        return is_executable_file(p);
    }
    let Some(path_var) = std::env::var_os("PATH") else {
        return false;
    };
    std::env::split_paths(&path_var).any(|dir| is_executable_file(&dir.join(bin)))
}

pub(super) fn is_executable_file(path: &Path) -> bool {
    fs::metadata(path)
        .map(|m| m.is_file() && (m.permissions().mode() & 0o111 != 0))
        .unwrap_or(false)
}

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

fn strip_field_codes(token: &str) -> Option<String> {
    let mut out = String::with_capacity(token.len());
    let mut chars = token.chars().peekable();
    let mut saw_field_code = false;
    while let Some(c) = chars.next() {
        if c == '%' {
            match chars.peek().copied() {
                Some('%') => {
                    chars.next();
                    out.push('%');
                }
                Some(code)
                    if matches!(
                        code,
                        'f' | 'F' | 'u' | 'U' | 'd' | 'D' | 'n' | 'N' | 'i' | 'c' | 'k' | 'v' | 'm'
                    ) =>
                {
                    chars.next();
                    saw_field_code = true;
                }
                Some(_) | None => {
                    out.push('%');
                }
            }
        } else {
            out.push(c);
        }
    }
    // Drop standalone field codes (`%u`, `%F`) or bare `flag=` after stripping a field code.
    if saw_field_code && (out.is_empty() || out.ends_with('=')) {
        None
    } else {
        Some(out)
    }
}

/// Tokenize a freedesktop `.desktop` `Exec=` line handling quotes, escapes, `%%`, and `%f/%u/...` codes.
fn parse_desktop_exec_tokens(raw: &str) -> Vec<String> {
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
                        if let Some(cleaned) = strip_field_codes(&cur) {
                            tokens.push(cleaned);
                        }
                        cur.clear();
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
        if let Some(cleaned) = strip_field_codes(&cur) {
            tokens.push(cleaned);
        }
    }
    tokens
}

/// Split saved CLI arguments respecting single/double quotes and backslash escapes.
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

fn shell_join_args(args: &[String]) -> String {
    args.iter()
        .map(|arg| {
            let needs_quote = arg.is_empty()
                || arg.chars().any(|c| {
                    c.is_whitespace() || matches!(c, '"' | '\'' | '\\' | '$' | '`' | ';' | '&' | '|')
                });
            if !needs_quote {
                arg.clone()
            } else {
                format!("'{}'", arg.replace('\'', "'\\''"))
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn parse_desktop_entry(path: &Path) -> Option<DesktopEntryData> {
    let content = fs::read_to_string(path).ok()?;
    let mut in_entry = false;
    let mut name = String::new();
    let mut exec_line = String::new();
    let mut url = String::new();
    let mut working_dir = String::new();
    let mut entry_type = String::new();
    let mut terminal = false;
    let mut icon = String::new();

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
            if exec_line.is_empty() {
                exec_line = v.trim().to_string();
            }
        } else if let Some(v) = line.strip_prefix("URL=") {
            if url.is_empty() {
                url = v.trim().to_string();
            }
        } else if let Some(v) = line.strip_prefix("Path=") {
            if working_dir.is_empty() {
                working_dir = v.trim().to_string();
            }
        } else if let Some(v) = line.strip_prefix("Type=") {
            if entry_type.is_empty() {
                entry_type = v.trim().to_string();
            }
        } else if let Some(v) = line.strip_prefix("Terminal=") {
            terminal = v.trim().eq_ignore_ascii_case("true");
        } else if let Some(v) = line.strip_prefix("Icon=") {
            if icon.is_empty() {
                icon = v.trim().to_string();
            }
        }
    }

    if name.is_empty() {
        name = path
            .file_stem()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_default();
    }

    let exec_tokens = if exec_line.is_empty() {
        Vec::new()
    } else {
        parse_desktop_exec_tokens(&exec_line)
    };

    Some(DesktopEntryData {
        name,
        exec_tokens,
        url,
        working_dir,
        entry_type,
        terminal,
        icon,
    })
}

pub(super) fn read_desktop_entry_icon(path: &Path) -> Option<String> {
    let entry = parse_desktop_entry(path)?;
    if entry.icon.trim().is_empty() {
        None
    } else {
        Some(entry.icon)
    }
}

fn push_unique(list: &mut Vec<String>, val: String) {
    let trimmed = val.trim().trim_matches('\'').trim_matches('"').to_string();
    if !trimmed.is_empty() && !list.iter().any(|existing| existing == &trimmed) {
        list.push(trimmed);
    }
}

fn active_icon_themes() -> Vec<String> {
    let mut themes = Vec::new();
    // Kali XFCE icon theme
    if let Ok(out) = Command::new("xfconf-query")
        .args(["-c", "xsettings", "-p", "/Net/IconThemeName"])
        .output()
    {
        if out.status.success() {
            push_unique(&mut themes, String::from_utf8_lossy(&out.stdout).to_string());
        }
    }
    // GNOME / GTK icon theme
    if let Ok(out) = Command::new("gsettings")
        .args(["get", "org.gnome.desktop.interface", "icon-theme"])
        .output()
    {
        if out.status.success() {
            push_unique(&mut themes, String::from_utf8_lossy(&out.stdout).to_string());
        }
    }
    // GTK3 settings.ini fallback
    if let Ok(home) = std::env::var("HOME") {
        let ini = PathBuf::from(home).join(".config/gtk-3.0/settings.ini");
        if let Ok(text) = fs::read_to_string(ini) {
            for line in text.lines() {
                if let Some(v) = line.trim().strip_prefix("gtk-icon-theme-name=") {
                    push_unique(&mut themes, v.to_string());
                }
            }
        }
    }
    // Common Kali / Linux fallback themes
    for fallback in [
        "Flat-Remix-Blue-Dark",
        "Flat-Remix-Blue",
        "Papirus-Dark",
        "Papirus",
        "Adwaita",
        "breeze-dark",
        "breeze",
        "Yaru",
        "gnome",
        "hicolor",
    ] {
        push_unique(&mut themes, fallback.to_string());
    }
    themes
}

fn icon_search_bases() -> (Vec<PathBuf>, Vec<PathBuf>) {
    let mut icon_dirs = Vec::new();
    let mut pixmap_dirs = Vec::new();
    let mut add_unique = |list: &mut Vec<PathBuf>, p: PathBuf| {
        if p.is_dir() && !list.iter().any(|existing| existing == &p) {
            list.push(p);
        }
    };

    if let Ok(xdg_data) = std::env::var("XDG_DATA_HOME") {
        let t = xdg_data.trim();
        if !t.is_empty() {
            add_unique(&mut icon_dirs, PathBuf::from(t).join("icons"));
            add_unique(&mut pixmap_dirs, PathBuf::from(t).join("pixmaps"));
        }
    }
    if let Ok(home) = std::env::var("HOME") {
        let h = PathBuf::from(home);
        add_unique(&mut icon_dirs, h.join(".local/share/icons"));
        add_unique(&mut icon_dirs, h.join(".icons"));
        add_unique(&mut icon_dirs, h.join(".local/share/flatpak/exports/share/icons"));
        add_unique(&mut pixmap_dirs, h.join(".local/share/pixmaps"));
    }

    let xdg_dirs = std::env::var("XDG_DATA_DIRS")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "/usr/local/share:/usr/share".into());
    for dir in xdg_dirs.split(':') {
        let d = dir.trim();
        if !d.is_empty() {
            add_unique(&mut icon_dirs, PathBuf::from(d).join("icons"));
            add_unique(&mut pixmap_dirs, PathBuf::from(d).join("pixmaps"));
        }
    }
    add_unique(&mut icon_dirs, PathBuf::from("/var/lib/flatpak/exports/share/icons"));
    add_unique(&mut icon_dirs, PathBuf::from("/usr/share/icons"));
    add_unique(&mut pixmap_dirs, PathBuf::from("/usr/share/pixmaps"));

    (icon_dirs, pixmap_dirs)
}

/// Resolve a freedesktop `Icon=` value (absolute path or theme icon name) to a real file on disk.
pub(super) fn resolve_icon_path(raw_icon: &str) -> Option<PathBuf> {
    let icon = expand_home(raw_icon);
    if icon.is_empty() {
        return None;
    }

    let as_path = Path::new(&icon);
    if as_path.is_absolute() {
        if as_path.is_file() {
            return Some(as_path.to_path_buf());
        }
        for ext in ["png", "svg", "jpg", "jpeg", "webp", "xpm"] {
            let cand = PathBuf::from(format!("{icon}.{ext}"));
            if cand.is_file() {
                return Some(cand);
            }
        }
        return None;
    }

    let stem = as_path
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| icon.clone());
    let mut names = vec![icon.clone()];
    if stem != icon {
        names.push(stem.clone());
    }

    let (icon_dirs, pixmap_dirs) = icon_search_bases();
    let themes = active_icon_themes();

    let subdirs = [
        "scalable/apps",
        "apps/scalable",
        "256x256/apps",
        "128x128/apps",
        "128x128@2x/apps",
        "apps/128",
        "96x96/apps",
        "apps/96",
        "64x64/apps",
        "64x64@2x/apps",
        "apps/64",
        "48x48/apps",
        "apps/48",
        "scalable/categories",
        "scalable/places",
        "scalable/devices",
        "scalable/mimetypes",
        "scalable/status",
        "scalable/actions",
        "32x32/apps",
        "apps/32",
        "24x24/apps",
        "apps/24",
        "16x16/apps",
        "apps/16",
    ];
    let preferred_exts = ["png", "svg", "jpg", "jpeg", "webp"];

    // Pass 1: Web-renderable icons (PNG/SVG/JPG/WebP) inside active & fallback themes
    for theme in &themes {
        for base in &icon_dirs {
            let theme_dir = base.join(theme);
            if !theme_dir.is_dir() {
                continue;
            }
            for sub in &subdirs {
                let dir = theme_dir.join(sub);
                if !dir.is_dir() {
                    continue;
                }
                for name in &names {
                    let exact = dir.join(name);
                    if exact.is_file() {
                        let e = exact
                            .extension()
                            .and_then(|x| x.to_str())
                            .map(|x| x.to_lowercase())
                            .unwrap_or_default();
                        if preferred_exts.contains(&e.as_str()) {
                            return Some(exact);
                        }
                    }
                    for ext in &preferred_exts {
                        let cand = dir.join(format!("{stem}.{ext}"));
                        if cand.is_file() {
                            return Some(cand);
                        }
                    }
                }
            }
        }
    }

    // Pass 2: Direct pixmaps & top-level icon dirs (PNG/SVG/JPG/WebP)
    for dir in pixmap_dirs.iter().chain(icon_dirs.iter()) {
        for name in &names {
            let exact = dir.join(name);
            if exact.is_file() {
                let e = exact
                    .extension()
                    .and_then(|x| x.to_str())
                    .map(|x| x.to_lowercase())
                    .unwrap_or_default();
                if preferred_exts.contains(&e.as_str()) {
                    return Some(exact);
                }
            }
            for ext in &preferred_exts {
                let cand = dir.join(format!("{stem}.{ext}"));
                if cand.is_file() {
                    return Some(cand);
                }
            }
        }
    }

    // Pass 3: Legacy XPM fallback (shelf.rs converts XPM -> PNG when ImageMagick is available)
    for dir in &pixmap_dirs {
        let cand = dir.join(format!("{stem}.xpm"));
        if cand.is_file() {
            return Some(cand);
        }
    }
    None
}

fn spawn_detached(cmd: &mut Command) -> bool {
    cmd.stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .is_ok()
}

fn find_terminal_launcher() -> Option<(&'static str, &'static [&'static str])> {
    let candidates: &[(&str, &[&str])] = &[
        ("qterminal", &["-e"]),
        ("xfce4-terminal", &["-x"]),
        ("gnome-terminal", &["--"]),
        ("konsole", &["-e"]),
        ("mate-terminal", &["-x"]),
        ("tilix", &["-e"]),
        ("kitty", &["--"]),
        ("alacritty", &["-e"]),
        ("x-terminal-emulator", &["-e"]),
        ("xterm", &["-e"]),
    ];
    for &(bin, flags) in candidates {
        if cmd_in_path(bin) {
            return Some((bin, flags));
        }
    }
    None
}

fn spawn_desktop_tokens(tokens: &[String], working_dir: &str, terminal: bool) -> bool {
    if tokens.is_empty() {
        return false;
    }

    let expanded_wd = expand_home(working_dir);
    let valid_wd = if !expanded_wd.is_empty() && Path::new(&expanded_wd).is_dir() {
        Some(expanded_wd)
    } else {
        None
    };

    if terminal {
        let Some((term_bin, term_flags)) = find_terminal_launcher() else {
            eprintln!("[Pyra] No terminal emulator found to launch: {}", tokens[0]);
            return false;
        };
        let mut cmd = Command::new(term_bin);
        cmd.args(term_flags).args(tokens);
        if let Some(ref wd) = valid_wd {
            cmd.current_dir(wd);
        }
        return spawn_detached(&mut cmd);
    }

    let prog = expand_home(&tokens[0]);
    let mut cmd = Command::new(&prog);
    cmd.args(&tokens[1..]);
    if let Some(ref wd) = valid_wd {
        cmd.current_dir(wd);
    }
    spawn_detached(&mut cmd)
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

pub fn open_target(target: &str) {
    open_target_ex(target, "", "");
}

/// Launch a URL, folder, `.desktop` app, or executable with proper quoting and terminal support.
pub fn open_target_ex(target: &str, args: &str, working_dir: &str) {
    let trimmed = target.trim();
    if trimmed.is_empty() {
        return;
    }

    if trimmed.starts_with("http://")
        || trimmed.starts_with("https://")
        || trimmed.starts_with("mailto:")
    {
        let _ = spawn_detached(Command::new("xdg-open").arg(trimmed));
        return;
    }

    let resolved_target = normalize_local_or_uri(trimmed);
    let p = Path::new(&resolved_target);
    if p.is_dir() {
        let _ = spawn_detached(Command::new("xdg-open").arg(&resolved_target));
        return;
    }

    let ext = p
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default();

    // `.desktop` launcher: execute parsed `Exec=` (handling quotes, `env`, `sh -c`, `Terminal=true`),
    // falling back to `gio launch` — never `xdg-open`, which can open it as plain text.
    if ext == "desktop" && p.is_file() {
        if let Some(entry) = parse_desktop_entry(p) {
            if entry.entry_type.eq_ignore_ascii_case("Link") && !entry.url.is_empty() {
                let _ = spawn_detached(Command::new("xdg-open").arg(&entry.url));
                return;
            }
            let wd = if !working_dir.trim().is_empty() {
                working_dir
            } else {
                &entry.working_dir
            };
            if !entry.exec_tokens.is_empty()
                && spawn_desktop_tokens(&entry.exec_tokens, wd, entry.terminal)
            {
                return;
            }
        }
        if cmd_in_path("gio")
            && spawn_detached(Command::new("gio").args(["launch", &resolved_target]))
        {
            return;
        }
        eprintln!("[Pyra] Failed to launch desktop entry: {resolved_target}");
        return;
    }

    let mut tokens = vec![resolved_target.clone()];
    if !args.trim().is_empty() {
        tokens.extend(split_shell_args(args));
    }
    if spawn_desktop_tokens(&tokens, working_dir, false) {
        return;
    }

    // Fall back to `xdg-open` only for real local files (documents, images, etc.)
    if p.is_file() && spawn_detached(Command::new("xdg-open").arg(&resolved_target)) {
        return;
    }
    eprintln!("[Pyra] Failed to launch target: {resolved_target}");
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

/// Resolve any dropped Linux item (`.desktop`, folder, AppImage, executable, or file).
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

    let ext = clean_path
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default();

    if ext == "desktop" {
        if let Some(entry) = parse_desktop_entry(clean_path) {
            if entry.entry_type.eq_ignore_ascii_case("Link") && !entry.url.is_empty() {
                return Some(ResolvedShortcut {
                    name: entry.name,
                    target: entry.url,
                    args: String::new(),
                    working_dir: String::new(),
                    kind: "url".into(),
                });
            }
            if !entry.exec_tokens.is_empty() {
                let first = entry.exec_tokens[0].as_str();
                let keep_desktop_ref = entry.terminal
                    || matches!(first, "env" | "sh" | "bash" | "/bin/sh" | "/bin/bash");
                if keep_desktop_ref {
                    return Some(ResolvedShortcut {
                        name: entry.name,
                        target: decoded,
                        args: String::new(),
                        working_dir: entry.working_dir,
                        kind: "app".into(),
                    });
                }
                return Some(ResolvedShortcut {
                    name: entry.name,
                    target: entry.exec_tokens[0].clone(),
                    args: shell_join_args(&entry.exec_tokens[1..]),
                    working_dir: entry.working_dir,
                    kind: "app".into(),
                });
            }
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

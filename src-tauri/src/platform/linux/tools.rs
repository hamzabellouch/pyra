use crate::platform::common::{OcrResult, TaskbarColor};
use std::fs;
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};

fn autostart_desktop_path() -> Option<PathBuf> {
    if let Ok(xdg) = std::env::var("XDG_CONFIG_HOME") {
        if !xdg.trim().is_empty() {
            return Some(PathBuf::from(xdg).join("autostart").join("pyra.desktop"));
        }
    }
    let home = std::env::var("HOME").ok()?;
    Some(
        PathBuf::from(home)
            .join(".config")
            .join("autostart")
            .join("pyra.desktop"),
    )
}

/// Detect Linux desktop dark/light preference (GNOME/GTK/KDE).
pub fn get_taskbar_color() -> TaskbarColor {
    let is_light = Command::new("gsettings")
        .args(["get", "org.gnome.desktop.interface", "color-scheme"])
        .output()
        .ok()
        .map(|o| {
            String::from_utf8_lossy(&o.stdout)
                .to_lowercase()
                .contains("light")
        })
        .unwrap_or(false);

    if is_light {
        TaskbarColor {
            r: 242,
            g: 243,
            b: 247,
            is_light: true,
        }
    } else {
        TaskbarColor {
            r: 24,
            g: 24,
            b: 28,
            is_light: false,
        }
    }
}

pub fn is_autostart_enabled() -> bool {
    autostart_desktop_path().map(|p| p.exists()).unwrap_or(false)
}

pub fn set_autostart(enabled: bool) -> bool {
    let Some(path) = autostart_desktop_path() else {
        return false;
    };
    if enabled {
        let Ok(exe) = std::env::current_exe() else {
            return false;
        };
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let body = format!(
            "[Desktop Entry]\nType=Application\nName=Pyra\nExec=\"{}\"\nX-GNOME-Autostart-enabled=true\n",
            exe.to_string_lossy()
        );
        fs::write(&path, body).is_ok()
    } else {
        if path.exists() {
            let _ = fs::remove_file(&path);
        }
        true
    }
}

pub fn copy_to_clipboard(text: &str) -> bool {
    let try_pipe = |bin: &str, args: &[&str]| -> bool {
        if let Ok(mut child) = Command::new(bin)
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
        {
            if let Some(ref mut stdin) = child.stdin {
                let _ = stdin.write_all(text.as_bytes());
            }
            return child.wait().map(|s| s.success()).unwrap_or(false);
        }
        false
    };

    if std::env::var("WAYLAND_DISPLAY").is_ok() && try_pipe("wl-copy", &[]) {
        return true;
    }
    try_pipe("xclip", &["-selection", "clipboard"])
        || try_pipe("xsel", &["--clipboard", "--input"])
}

/// Interactive region screenshot across Wayland (`grim`+`slurp`) and X11 desktop tools.
pub fn take_screenshot() {
    if std::env::var("WAYLAND_DISPLAY").is_ok() {
        let _ = Command::new("sh")
            .args(["-c", "grim -g \"$(slurp)\" - | wl-copy"])
            .spawn();
        return;
    }
    for (bin, args) in [
        ("gnome-screenshot", &["-a"][..]),
        ("spectacle", &["-r"][..]),
        ("flameshot", &["gui"][..]),
        ("xfce4-screenshooter", &["-r"][..]),
        ("scrot", &["-s"][..]),
    ] {
        if Command::new(bin).args(args).spawn().is_ok() {
            return;
        }
    }
}

fn normalize_hex(raw: &str) -> Option<String> {
    let s = raw.trim();
    if let Some(rest) = s.strip_prefix('#') {
        if rest.len() >= 6 && rest[..6].chars().all(|c| c.is_ascii_hexdigit()) {
            return Some(format!("#{}", rest[..6].to_uppercase()));
        }
    }
    None
}

/// Pick a screen pixel color using the best available Linux picker.
pub fn pick_screen_color() -> Option<String> {
    let candidates: &[(&str, &[&str])] = &[
        ("hyprpicker", &["-a"]),
        ("gpick", &["-o", "-s"]),
        ("grabc", &[]),
        ("zenity", &["--color-selection"]),
    ];
    for (bin, args) in candidates {
        if let Ok(out) = Command::new(bin).args(*args).output() {
            if out.status.success() {
                let text = String::from_utf8_lossy(&out.stdout);
                if let Some(hex) = normalize_hex(&text) {
                    let _ = copy_to_clipboard(&hex);
                    return Some(hex);
                }
                // Parse zenity `rgb(R,G,B)` format
                if let Some(inner) = text.trim().strip_prefix("rgb(").and_then(|t| t.strip_suffix(')'))
                {
                    let vals: Vec<u8> = inner
                        .split(',')
                        .filter_map(|p| p.trim().parse::<u8>().ok())
                        .collect();
                    if vals.len() >= 3 {
                        let hex = format!("#{:02X}{:02X}{:02X}", vals[0], vals[1], vals[2]);
                        let _ = copy_to_clipboard(&hex);
                        return Some(hex);
                    }
                }
            }
        }
    }
    None
}

fn capture_region_to_png(out_path: &PathBuf) -> bool {
    let p = out_path.to_string_lossy().to_string();
    if std::env::var("WAYLAND_DISPLAY").is_ok() {
        if let Ok(geom) = Command::new("slurp").output() {
            if geom.status.success() {
                let g = String::from_utf8_lossy(&geom.stdout).trim().to_string();
                if !g.is_empty()
                    && Command::new("grim")
                        .args(["-g", &g, &p])
                        .status()
                        .map(|s| s.success())
                        .unwrap_or(false)
                {
                    return true;
                }
            }
        }
    }
    for (bin, args) in [
        ("maim", vec!["-s", &p]),
        ("scrot", vec!["-s", &p]),
        ("gnome-screenshot", vec!["-a", "-f", &p]),
        ("import", vec![&p]),
    ] {
        if Command::new(bin)
            .args(&args)
            .status()
            .map(|s| s.success())
            .unwrap_or(false)
            && out_path.exists()
        {
            return true;
        }
    }
    false
}

/// Interactive region screenshot + offline Tesseract OCR (Arabic / French / English).
pub fn capture_screen_ocr(lang: &str) -> Option<OcrResult> {
    let tmp = std::env::temp_dir().join(format!("pyra_ocr_{}.png", std::process::id()));
    if !capture_region_to_png(&tmp) {
        let _ = fs::remove_file(&tmp);
        return None;
    }

    let tess_lang = match lang {
        "ar" => "ara+eng",
        "fr" => "fra+eng",
        _ => "eng+ara",
    };

    let mut out = Command::new("tesseract")
        .arg(&tmp)
        .args(["stdout", "-l", tess_lang])
        .output();
    if matches!(&out, Ok(o) if !o.status.success()) {
        out = Command::new("tesseract")
            .arg(&tmp)
            .args(["stdout"])
            .output();
    }

    let _ = fs::remove_file(&tmp);

    match out {
        Ok(o) if o.status.success() => {
            let text = String::from_utf8_lossy(&o.stdout).trim().to_string();
            if text.is_empty() {
                Some(OcrResult {
                    ok: false,
                    text: String::new(),
                    message: "No text found".into(),
                })
            } else {
                let _ = copy_to_clipboard(&text);
                Some(OcrResult {
                    ok: true,
                    text,
                    message: "Copied".into(),
                })
            }
        }
        Ok(_) => Some(OcrResult {
            ok: false,
            text: String::new(),
            message: "OCR failed".into(),
        }),
        Err(_) => Some(OcrResult {
            ok: false,
            text: String::new(),
            message: "Install tesseract-ocr".into(),
        }),
    }
}

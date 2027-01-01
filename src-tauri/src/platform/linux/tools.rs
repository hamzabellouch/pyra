use crate::platform::common::{OcrResult, TaskbarColor};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

static OCR_TEMP_SEQ: AtomicU64 = AtomicU64::new(0);

fn unique_ocr_temp_png() -> PathBuf {
    let seq = OCR_TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    std::env::temp_dir().join(format!("pyra_ocr_{}_{}_{}.png", std::process::id(), seq, nanos))
}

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

/// Detect Linux desktop dark/light preference across GNOME, Kali XFCE, and GTK settings.
pub fn get_taskbar_color() -> TaskbarColor {
    let mut detected_light: Option<bool> = None;

    // 1) GNOME / Freedesktop color-scheme
    if let Ok(out) = Command::new("gsettings")
        .args(["get", "org.gnome.desktop.interface", "color-scheme"])
        .output()
    {
        if out.status.success() {
            let s = String::from_utf8_lossy(&out.stdout).to_lowercase();
            if s.contains("dark") {
                detected_light = Some(false);
            } else if s.contains("light") {
                detected_light = Some(true);
            }
        }
    }

    // 2) XFCE theme name (e.g. Kali-Dark vs Kali-Light)
    if detected_light.is_none() {
        if let Ok(out) = Command::new("xfconf-query")
            .args(["-c", "xsettings", "-p", "/Net/ThemeName"])
            .output()
        {
            if out.status.success() {
                let s = String::from_utf8_lossy(&out.stdout).to_lowercase();
                if s.contains("dark") {
                    detected_light = Some(false);
                } else if s.contains("light") {
                    detected_light = Some(true);
                }
            }
        }
    }

    // 3) GTK3 settings.ini fallback
    if detected_light.is_none() {
        if let Ok(home) = std::env::var("HOME") {
            let ini = PathBuf::from(home).join(".config/gtk-3.0/settings.ini");
            if let Ok(text) = fs::read_to_string(ini) {
                for line in text.lines() {
                    let t = line.trim().to_lowercase();
                    if let Some(v) = t.strip_prefix("gtk-application-prefer-dark-theme=") {
                        if v == "1" || v == "true" {
                            detected_light = Some(false);
                        } else if v == "0" || v == "false" {
                            detected_light = Some(true);
                        }
                    } else if detected_light.is_none() {
                        if let Some(v) = t.strip_prefix("gtk-theme-name=") {
                            if v.contains("dark") {
                                detected_light = Some(false);
                            } else if v.contains("light") {
                                detected_light = Some(true);
                            }
                        }
                    }
                }
            }
        }
    }

    if detected_light.unwrap_or(false) {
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
        // Use `$APPIMAGE` when running from an AppImage mount so autostart survives reboot!
        let exec_path = std::env::var_os("APPIMAGE")
            .map(PathBuf::from)
            .filter(|p| !p.as_os_str().is_empty())
            .or_else(|| std::env::current_exe().ok());
        let Some(exe) = exec_path else {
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

fn is_xfce_desktop() -> bool {
    std::env::var("XDG_CURRENT_DESKTOP")
        .map(|s| s.to_uppercase().contains("XFCE"))
        .unwrap_or(false)
}

/// Interactive region screenshot across Wayland and X11 desktop environments (including Kali XFCE).
pub fn take_screenshot() {
    let is_wayland = std::env::var("WAYLAND_DISPLAY").is_ok();
    if is_wayland
        && super::windows_ctl::cmd_in_path("grim")
        && super::windows_ctl::cmd_in_path("slurp")
        && super::windows_ctl::cmd_in_path("wl-copy")
    {
        let _ = Command::new("sh")
            .args([
                "-c",
                "g=$(slurp) || exit 0; [ -n \"$g\" ] && grim -g \"$g\" - | wl-copy",
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn();
        return;
    }

    let order: &[(&str, &[&str])] = if is_xfce_desktop() {
        &[
            ("xfce4-screenshooter", &["-r"]),
            ("flameshot", &["gui"]),
            ("gnome-screenshot", &["-a"]),
            ("spectacle", &["-r"]),
            ("scrot", &["-s"]),
        ]
    } else {
        &[
            ("gnome-screenshot", &["-a"]),
            ("spectacle", &["-r"]),
            ("flameshot", &["gui"]),
            ("xfce4-screenshooter", &["-r"]),
            ("scrot", &["-s"]),
        ]
    };

    for &(bin, args) in order {
        if super::windows_ctl::cmd_in_path(bin)
            && Command::new(bin)
                .args(args)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .is_ok()
        {
            return;
        }
    }
    eprintln!("[Pyra] No screenshot tool found on Linux.");
}

fn normalize_hex(raw: &str) -> Option<String> {
    for line in raw.lines().rev() {
        let s = line.trim();
        if let Some(rest) = s.strip_prefix('#') {
            if rest.len() >= 6 && rest[..6].chars().all(|c| c.is_ascii_hexdigit()) {
                return Some(format!("#{}", rest[..6].to_uppercase()));
            }
        }
        // Parse zenity `rgb(R,G,B)` or `rgba(R,G,B,A)` output
        let inner = s
            .strip_prefix("rgba(")
            .or_else(|| s.strip_prefix("rgb("))
            .and_then(|t| t.strip_suffix(')'));
        if let Some(csv) = inner {
            let vals: Vec<u8> = csv
                .split(',')
                .take(3)
                .filter_map(|p| p.trim().parse::<u8>().ok())
                .collect();
            if vals.len() == 3 {
                return Some(format!("#{:02X}{:02X}{:02X}", vals[0], vals[1], vals[2]));
            }
        }
    }
    None
}

/// Parse a single-pixel binary P6 PPM image emitted by `grim -g "X,Y 1x1" -t ppm -`.
fn parse_ppm_p6_pixel(bytes: &[u8]) -> Option<String> {
    let mut i = 0usize;
    let mut read_token = || -> Option<String> {
        loop {
            while i < bytes.len() && bytes[i].is_ascii_whitespace() {
                i += 1;
            }
            if i < bytes.len() && bytes[i] == b'#' {
                while i < bytes.len() && bytes[i] != b'\n' {
                    i += 1;
                }
                continue;
            }
            break;
        }
        let start = i;
        while i < bytes.len() && !bytes[i].is_ascii_whitespace() && bytes[i] != b'#' {
            i += 1;
        }
        if start == i {
            return None;
        }
        Some(String::from_utf8_lossy(&bytes[start..i]).to_string())
    };

    if read_token()?.as_str() != "P6" {
        return None;
    }
    let w: usize = read_token()?.parse().ok()?;
    let h: usize = read_token()?.parse().ok()?;
    let maxval: usize = read_token()?.parse().ok()?;
    if w == 0 || h == 0 || maxval == 0 || maxval > 255 || i >= bytes.len() {
        return None;
    }
    // Single whitespace separator precedes raw RGB bytes in P6 PPM
    i += 1;
    if i + 3 > bytes.len() {
        return None;
    }
    Some(format!(
        "#{:02X}{:02X}{:02X}",
        bytes[i],
        bytes[i + 1],
        bytes[i + 2]
    ))
}

enum PortalPickResult {
    Picked(String),
    Cancelled,
    Unavailable,
}

/// Pick a screen pixel via the native `xdg-desktop-portal` Screenshot.PickColor API
/// (single D-Bus connection via `python3` PyGObject — works on GNOME, KDE, and XFCE Wayland/X11).
fn pick_color_via_portal() -> PortalPickResult {
    if !super::windows_ctl::cmd_in_path("python3") {
        return PortalPickResult::Unavailable;
    }
    const SCRIPT: &str = r##"import os, sys
try:
    import gi
    gi.require_version("Gio", "2.0")
    gi.require_version("GLib", "2.0")
    from gi.repository import Gio, GLib
except Exception:
    sys.exit(2)

try:
    bus = Gio.bus_get_sync(Gio.BusType.SESSION, None)
    token = f"pyra_{os.getpid()}"
    unique = bus.get_unique_name().lstrip(":").replace(".", "_")
    req_path = f"/org/freedesktop/portal/desktop/request/{unique}/{token}"
except Exception:
    sys.exit(2)

loop = GLib.MainLoop()
exit_code = [1]

def on_resp(conn, sender, path, iface, sig, params, *args):
    code, res = params.unpack()
    if code == 0 and "color" in res:
        r, g, b = res["color"]
        ri = max(0, min(255, round(r * 255)))
        gi_ = max(0, min(255, round(g * 255)))
        bi = max(0, min(255, round(b * 255)))
        print(f"#{ri:02X}{gi_:02X}{bi:02X}", flush=True)
        exit_code[0] = 0
    else:
        exit_code[0] = 1
    loop.quit()

sub_id = bus.signal_subscribe(
    "org.freedesktop.portal.Desktop",
    "org.freedesktop.portal.Request",
    "Response",
    req_path,
    None,
    Gio.DBusSignalFlags.NONE,
    on_resp,
    None,
)
try:
    bus.call_sync(
        "org.freedesktop.portal.Desktop",
        "/org/freedesktop/portal/desktop",
        "org.freedesktop.portal.Screenshot",
        "PickColor",
        GLib.Variant("(sa{sv})", ("", {"handle_token": GLib.Variant("s", token)})),
        None,
        Gio.DBusCallFlags.NONE,
        5000,
        None,
    )
except Exception:
    bus.signal_unsubscribe(sub_id)
    sys.exit(2)

GLib.timeout_add_seconds(30, lambda: (loop.quit(), False)[1])
loop.run()
bus.signal_unsubscribe(sub_id)
sys.exit(exit_code[0])
"##;

    let Ok(out) = Command::new("python3").args(["-c", SCRIPT]).output() else {
        return PortalPickResult::Unavailable;
    };
    match out.status.code() {
        Some(0) => {
            if let Some(hex) = normalize_hex(&String::from_utf8_lossy(&out.stdout)) {
                PortalPickResult::Picked(hex)
            } else {
                PortalPickResult::Unavailable
            }
        }
        Some(1) => PortalPickResult::Cancelled,
        _ => PortalPickResult::Unavailable,
    }
}

/// Pick a screen pixel color using the best available Linux picker.
pub fn pick_screen_color() -> Option<String> {
    let is_wayland = std::env::var("WAYLAND_DISPLAY").is_ok();

    if is_wayland
        && super::windows_ctl::cmd_in_path("slurp")
        && super::windows_ctl::cmd_in_path("grim")
    {
        if let Ok(geom) = Command::new("slurp").arg("-p").output() {
            if geom.status.success() {
                let g = String::from_utf8_lossy(&geom.stdout).trim().to_string();
                if !g.is_empty() {
                    if let Ok(ppm) = Command::new("grim").args(["-g", &g, "-t", "ppm", "-"]).output()
                    {
                        if ppm.status.success() {
                            if let Some(hex) = parse_ppm_p6_pixel(&ppm.stdout) {
                                if !copy_to_clipboard(&hex) {
                                    eprintln!("[Pyra] Install xclip or wl-copy to copy color {hex}");
                                }
                                return Some(hex);
                            }
                        }
                    }
                }
            } else {
                // User cancelled slurp
                return None;
            }
        }
    }

    let candidates: &[(&str, &[&str])] = &[
        ("hyprpicker", &["-a"]),
        ("xcolor", &[]),
        ("gpick", &["-o", "-s"]),
        ("grabc", &[]),
    ];
    for &(bin, args) in candidates {
        if !super::windows_ctl::cmd_in_path(bin) {
            continue;
        }
        if let Ok(out) = Command::new(bin).args(args).output() {
            if out.status.success() {
                let text = String::from_utf8_lossy(&out.stdout);
                if let Some(hex) = normalize_hex(&text) {
                    if !copy_to_clipboard(&hex) {
                        eprintln!("[Pyra] Install xclip or wl-copy to copy color {hex}");
                    }
                    return Some(hex);
                }
            } else {
                // Stop if an interactive picker was run and explicitly cancelled by user
                return None;
            }
        }
    }

    // Native portal picker (GNOME/KDE/XFCE with xdg-desktop-portal)
    match pick_color_via_portal() {
        PortalPickResult::Picked(hex) => {
            if !copy_to_clipboard(&hex) {
                eprintln!("[Pyra] Install xclip or wl-copy to copy color {hex}");
            }
            return Some(hex);
        }
        PortalPickResult::Cancelled => return None,
        PortalPickResult::Unavailable => {}
    }

    // Last-resort dialog picker
    if super::windows_ctl::cmd_in_path("zenity") {
        if let Ok(out) = Command::new("zenity").args(["--color-selection"]).output() {
            if out.status.success() {
                let text = String::from_utf8_lossy(&out.stdout);
                if let Some(hex) = normalize_hex(&text) {
                    if !copy_to_clipboard(&hex) {
                        eprintln!("[Pyra] Install xclip or wl-copy to copy color {hex}");
                    }
                    return Some(hex);
                }
            }
        }
    }
    None
}

enum CaptureOutcome {
    Captured,
    Cancelled,
    NoTool,
}

fn is_valid_png_file(path: &Path) -> bool {
    let Ok(bytes) = fs::read(path) else {
        return false;
    };
    bytes.len() > 24 && &bytes[0..8] == b"\x89PNG\r\n\x1a\n"
}

fn capture_region_to_png(out_path: &Path) -> CaptureOutcome {
    let p = out_path.to_string_lossy().to_string();

    if std::env::var("WAYLAND_DISPLAY").is_ok()
        && super::windows_ctl::cmd_in_path("slurp")
        && super::windows_ctl::cmd_in_path("grim")
    {
        match Command::new("slurp").output() {
            Ok(geom) if geom.status.success() => {
                let g = String::from_utf8_lossy(&geom.stdout).trim().to_string();
                if g.is_empty() {
                    return CaptureOutcome::Cancelled;
                }
                if Command::new("grim")
                    .args(["-g", &g, &p])
                    .status()
                    .map(|s| s.success())
                    .unwrap_or(false)
                    && is_valid_png_file(out_path)
                {
                    return CaptureOutcome::Captured;
                }
                return CaptureOutcome::Cancelled;
            }
            Ok(_) => return CaptureOutcome::Cancelled,
            Err(_) => {}
        }
    }

    let x11_tools: Vec<(&str, Vec<&str>)> = if is_xfce_desktop() {
        vec![
            ("xfce4-screenshooter", vec!["-r", "-s", &p]),
            ("maim", vec!["-s", &p]),
            ("scrot", vec!["-s", &p]),
            ("gnome-screenshot", vec!["-a", "-f", &p]),
            ("spectacle", vec!["-r", "-b", "-n", "-o", &p]),
            ("import", vec![&p]),
        ]
    } else {
        vec![
            ("maim", vec!["-s", &p]),
            ("scrot", vec!["-s", &p]),
            ("xfce4-screenshooter", vec!["-r", "-s", &p]),
            ("gnome-screenshot", vec!["-a", "-f", &p]),
            ("spectacle", vec!["-r", "-b", "-n", "-o", &p]),
            ("import", vec![&p]),
        ]
    };

    for (bin, args) in x11_tools {
        if !super::windows_ctl::cmd_in_path(bin) {
            continue;
        }
        return match Command::new(bin).args(&args).status() {
            Ok(st) if st.success() && is_valid_png_file(out_path) => CaptureOutcome::Captured,
            _ => CaptureOutcome::Cancelled,
        };
    }

    if super::windows_ctl::cmd_in_path("flameshot") {
        return match Command::new("flameshot").args(["gui", "-r"]).output() {
            Ok(out)
                if out.status.success()
                    && out.stdout.len() > 24
                    && &out.stdout[0..8] == b"\x89PNG\r\n\x1a\n" =>
            {
                if fs::write(out_path, &out.stdout).is_ok() {
                    CaptureOutcome::Captured
                } else {
                    CaptureOutcome::Cancelled
                }
            }
            _ => CaptureOutcome::Cancelled,
        };
    }

    CaptureOutcome::NoTool
}

/// Interactive region screenshot + offline Tesseract OCR (Arabic / French / English).
pub fn capture_screen_ocr(lang: &str) -> Option<OcrResult> {
    let tmp = unique_ocr_temp_png();
    match capture_region_to_png(&tmp) {
        CaptureOutcome::Captured => {}
        CaptureOutcome::Cancelled => {
            let _ = fs::remove_file(&tmp);
            return None;
        }
        CaptureOutcome::NoTool => {
            let _ = fs::remove_file(&tmp);
            return Some(OcrResult {
                ok: false,
                text: String::new(),
                message: "Install xfce4-screenshooter, maim, or scrot".into(),
            });
        }
    }

    if !super::windows_ctl::cmd_in_path("tesseract") {
        let _ = fs::remove_file(&tmp);
        return Some(OcrResult {
            ok: false,
            text: String::new(),
            message: "Install tesseract-ocr".into(),
        });
    }

    let (preferred_langs, fallback_lang, missing_pack_hint): (&[&str], &str, Option<&str>) =
        match lang {
            "ar" => (&["ara+eng", "ara"], "eng", Some("tesseract-ocr-ara")),
            "fr" => (&["fra+eng", "fra"], "eng", Some("tesseract-ocr-fra")),
            _ => (&["eng"], "eng", None),
        };

    let mut used_fallback = false;
    let mut final_out = None;
    for l in preferred_langs {
        if let Ok(o) = Command::new("tesseract")
            .arg(&tmp)
            .args(["stdout", "-l", l])
            .output()
        {
            if o.status.success() {
                final_out = Some(o);
                break;
            }
            final_out = Some(o);
        }
    }
    if !matches!(&final_out, Some(o) if o.status.success()) {
        if let Ok(o) = Command::new("tesseract")
            .arg(&tmp)
            .args(["stdout", "-l", fallback_lang])
            .output()
        {
            if o.status.success() {
                used_fallback = missing_pack_hint.is_some();
            }
            final_out = Some(o);
        }
    }

    let _ = fs::remove_file(&tmp);

    match final_out {
        Some(o) if o.status.success() => {
            let text = String::from_utf8_lossy(&o.stdout).trim().to_string();
            if text.is_empty() {
                Some(OcrResult {
                    ok: false,
                    text: String::new(),
                    message: "No text found".into(),
                })
            } else if copy_to_clipboard(&text) {
                let msg = if used_fallback {
                    format!("Copied (install {})", missing_pack_hint.unwrap_or(""))
                } else {
                    "Copied".into()
                };
                Some(OcrResult {
                    ok: true,
                    text,
                    message: msg,
                })
            } else {
                Some(OcrResult {
                    ok: false,
                    text,
                    message: "Install xclip or wl-copy".into(),
                })
            }
        }
        Some(_) => Some(OcrResult {
            ok: false,
            text: String::new(),
            message: "OCR failed".into(),
        }),
        None => Some(OcrResult {
            ok: false,
            text: String::new(),
            message: "Install tesseract-ocr".into(),
        }),
    }
}

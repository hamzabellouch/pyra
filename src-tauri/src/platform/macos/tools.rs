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

fn cmd_in_path(bin: &str) -> bool {
    use std::os::unix::fs::PermissionsExt;
    let Some(path_var) = std::env::var_os("PATH") else {
        return false;
    };
    std::env::split_paths(&path_var).any(|dir| {
        fs::metadata(dir.join(bin))
            .map(|m| m.is_file() && (m.permissions().mode() & 0o111 != 0))
            .unwrap_or(false)
    })
}

fn has_xcode_cli_tools() -> bool {
    Command::new("xcode-select")
        .arg("-p")
        .stderr(Stdio::null())
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| {
            let p = String::from_utf8_lossy(&o.stdout).trim().to_string();
            !p.is_empty() && Path::new(&p).is_dir()
        })
        .unwrap_or(false)
}

fn launch_agent_path() -> Option<PathBuf> {
    let home = std::env::var("HOME").ok()?;
    Some(
        PathBuf::from(home)
            .join("Library")
            .join("LaunchAgents")
            .join("com.pyra.app.plist"),
    )
}

/// Detect macOS Light/Dark appearance and return matching translucent menu bar tint.
pub fn get_taskbar_color() -> TaskbarColor {
    let is_dark = Command::new("defaults")
        .args(["read", "-g", "AppleInterfaceStyle"])
        .stderr(Stdio::null())
        .output()
        .ok()
        .map(|o| {
            o.status.success()
                && String::from_utf8_lossy(&o.stdout)
                    .trim()
                    .eq_ignore_ascii_case("dark")
        })
        .unwrap_or(false);

    if is_dark {
        TaskbarColor {
            r: 28,
            g: 28,
            b: 30,
            is_light: false,
        }
    } else {
        TaskbarColor {
            r: 245,
            g: 245,
            b: 247,
            is_light: true,
        }
    }
}

pub fn is_autostart_enabled() -> bool {
    launch_agent_path().map(|p| p.exists()).unwrap_or(false)
}

fn xml_escape(raw: &str) -> String {
    raw.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

pub fn set_autostart(enabled: bool) -> bool {
    let Some(plist) = launch_agent_path() else {
        return false;
    };
    if enabled {
        let Ok(exe) = std::env::current_exe() else {
            return false;
        };
        let exe_str = exe.to_string_lossy();
        // Refuse temporary DMG mounts or macOS AppTranslocation paths that vanish after eject/reboot.
        if exe_str.starts_with("/Volumes/") || exe_str.contains("/AppTranslocation/") {
            eprintln!("[Pyra] Move Pyra.app to /Applications before enabling autostart (current: {exe_str}).");
            return false;
        }
        if let Some(parent) = plist.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let body = format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>Label</key>
  <string>com.pyra.app</string>
  <key>ProgramArguments</key>
  <array>
    <string>{}</string>
  </array>
  <key>ProcessType</key>
  <string>Interactive</string>
  <key>RunAtLoad</key>
  <true/>
</dict>
</plist>
"#,
            xml_escape(&exe_str)
        );
        fs::write(&plist, body).is_ok()
    } else {
        if plist.exists() {
            let _ = Command::new("launchctl")
                .args(["unload", "-w"])
                .arg(&plist)
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
            let _ = fs::remove_file(&plist);
        }
        true
    }
}

pub fn copy_to_clipboard(text: &str) -> bool {
    if let Ok(mut child) = Command::new("pbcopy")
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
}

/// Interactive native macOS screenshot directly to clipboard (`screencapture -i -c`).
pub fn take_screenshot() {
    let _ = Command::new("screencapture")
        .args(["-i", "-c"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
}

/// Native macOS color picker (activated so the magnifying eyedropper panel never opens behind apps).
pub fn pick_screen_color() -> Option<String> {
    let script = "activate\nchoose color";
    let out = Command::new("osascript").args(["-e", script]).output().ok()?;
    if !out.status.success() {
        return None;
    }
    // Returns "r, g, b" in 0..65535
    let raw = String::from_utf8_lossy(&out.stdout);
    let vals: Vec<u32> = raw
        .split(',')
        .filter_map(|p| p.trim().parse::<u32>().ok())
        .collect();
    if vals.len() < 3 {
        return None;
    }
    let r = ((vals[0].min(65535) + 128) / 257).min(255) as u8;
    let g = ((vals[1].min(65535) + 128) / 257).min(255) as u8;
    let b = ((vals[2].min(65535) + 128) / 257).min(255) as u8;
    let hex = format!("#{r:02X}{g:02X}{b:02X}");
    if !copy_to_clipboard(&hex) {
        eprintln!("[Pyra] Failed to copy color {hex} via pbcopy.");
    }
    Some(hex)
}

fn is_valid_png_file(path: &Path) -> bool {
    let Ok(bytes) = fs::read(path) else {
        return false;
    };
    bytes.len() > 24 && &bytes[0..8] == b"\x89PNG\r\n\x1a\n"
}

fn run_apple_vision_ocr(tmp: &Path, lang: &str) -> Option<String> {
    // Only invoke `swift` when Command Line Tools are genuinely installed;
    // otherwise `/usr/bin/swift` triggers macOS's developer-tools installer popup!
    if !has_xcode_cli_tools() || !cmd_in_path("swift") {
        return None;
    }

    let langs = match lang {
        "ar" => "ar-SA,en-US",
        "fr" => "fr-FR,en-US",
        _ => "en-US",
    };
    let tmp_str = tmp
        .to_string_lossy()
        .replace('\\', "\\\\")
        .replace('"', "\\\"");

    // Feed Swift script via stdin (`swift -`) so macOS 11/12 (Swift < 5.8) works without `-e`.
    let swift_script = format!(
        r#"import Foundation
import Vision
import AppKit

guard let img = NSImage(contentsOfFile: "{tmp_str}"),
      let cg = img.cgImage(forProposedRect: nil, context: nil, hints: nil) else {{
    exit(1)
}}
let req = VNRecognizeTextRequest()
req.recognitionLevel = .accurate
req.usesLanguageCorrection = true
req.recognitionLanguages = "{langs}".components(separatedBy: ",")
if #available(macOS 13.0, *) {{
    req.automaticallyDetectsLanguage = true
}}
let handler = VNImageRequestHandler(cgImage: cg, options: [:])
try handler.perform([req])
let text = (req.results ?? []).compactMap {{ $0.topCandidates(1).first?.string }}.joined(separator: "\n")
print(text)
"#
    );

    let mut child = Command::new("swift")
        .arg("-")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    if let Some(ref mut stdin) = child.stdin {
        let _ = stdin.write_all(swift_script.as_bytes());
    }
    let out = child.wait_with_output().ok()?;
    if !out.status.success() {
        return None;
    }
    Some(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

/// Interactive macOS screen region OCR: captures selection via `screencapture -i -s`,
/// then runs Apple Vision OCR (if Xcode CLI tools are installed, via `swift -` for macOS 11+)
/// with offline `tesseract` fallback.
pub fn capture_screen_ocr(lang: &str) -> Option<OcrResult> {
    let tmp = unique_ocr_temp_png();
    let status = Command::new("screencapture")
        .args(["-i", "-s"])
        .arg(&tmp)
        .status()
        .ok()?;
    if !status.success() || !is_valid_png_file(&tmp) {
        let _ = fs::remove_file(&tmp);
        return None;
    }

    let vision_available = has_xcode_cli_tools() && cmd_in_path("swift");
    let mut ocr_text = if vision_available {
        run_apple_vision_ocr(&tmp, lang)
    } else {
        None
    };
    let mut used_fallback = false;
    let mut missing_hint: Option<&str> = None;
    let mut engine_available = vision_available;

    if ocr_text.is_none() && cmd_in_path("tesseract") {
        engine_available = true;
        let (preferred, fallback, hint): (&[&str], &str, Option<&str>) = match lang {
            "ar" => (&["ara+eng", "ara"], "eng", Some("tesseract-lang ara")),
            "fr" => (&["fra+eng", "fra"], "eng", Some("tesseract-lang fra")),
            _ => (&["eng"], "eng", None),
        };
        let mut tess_out = None;
        for l in preferred {
            if let Ok(o) = Command::new("tesseract")
                .arg(&tmp)
                .args(["stdout", "-l", l])
                .output()
            {
                if o.status.success() {
                    tess_out = Some(o);
                    break;
                }
                tess_out = Some(o);
            }
        }
        if !matches!(&tess_out, Some(o) if o.status.success()) {
            if let Ok(o) = Command::new("tesseract")
                .arg(&tmp)
                .args(["stdout", "-l", fallback])
                .output()
            {
                if o.status.success() {
                    used_fallback = hint.is_some();
                    missing_hint = hint;
                }
                tess_out = Some(o);
            }
        }
        if let Some(o) = tess_out {
            if o.status.success() {
                ocr_text = Some(String::from_utf8_lossy(&o.stdout).trim().to_string());
            }
        }
    }

    let _ = fs::remove_file(&tmp);

    if !engine_available {
        return Some(OcrResult {
            ok: false,
            text: String::new(),
            message: "Install Xcode CLT or tesseract".into(),
        });
    }

    let text = ocr_text.unwrap_or_default();
    if text.is_empty() {
        Some(OcrResult {
            ok: false,
            text: String::new(),
            message: "No text found".into(),
        })
    } else if copy_to_clipboard(&text) {
        let msg = if used_fallback {
            format!("Copied (install {})", missing_hint.unwrap_or(""))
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
            message: "Clipboard copy failed".into(),
        })
    }
}

use crate::platform::common::{OcrResult, TaskbarColor};
use std::fs;
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};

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
        .output()
        .ok()
        .map(|o| {
            String::from_utf8_lossy(&o.stdout)
                .trim()
                .eq_ignore_ascii_case("dark")
        })
        .unwrap_or(true);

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

pub fn set_autostart(enabled: bool) -> bool {
    let Some(plist) = launch_agent_path() else {
        return false;
    };
    if enabled {
        let Ok(exe) = std::env::current_exe() else {
            return false;
        };
        if let Some(parent) = plist.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let exe_escaped = exe
            .to_string_lossy()
            .replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;");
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
  <key>RunAtLoad</key>
  <true/>
</dict>
</plist>
"#,
            exe_escaped
        );
        fs::write(&plist, body).is_ok()
    } else {
        if plist.exists() {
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
    let _ = Command::new("screencapture").args(["-i", "-c"]).spawn();
}

/// Native macOS color picker (includes built-in magnifying eyedropper).
pub fn pick_screen_color() -> Option<String> {
    let out = Command::new("osascript")
        .args(["-e", "choose color"])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    // Returns "r, g, b" in 0..65535
    let raw = String::from_utf8_lossy(&out.stdout);
    let vals: Vec<u16> = raw
        .split(',')
        .filter_map(|p| p.trim().parse::<u16>().ok())
        .collect();
    if vals.len() < 3 {
        return None;
    }
    let r = (vals[0] / 257) as u8;
    let g = (vals[1] / 257) as u8;
    let b = (vals[2] / 257) as u8;
    let hex = format!("#{r:02X}{g:02X}{b:02X}");
    let _ = copy_to_clipboard(&hex);
    Some(hex)
}

/// Interactive macOS screen region OCR: captures selection via `screencapture -i`,
/// then runs built-in Apple Vision OCR (zero external installs, supports Arabic/French/English)
/// with `tesseract` fallback.
pub fn capture_screen_ocr(lang: &str) -> Option<OcrResult> {
    let tmp = std::env::temp_dir().join(format!("pyra_ocr_{}.png", std::process::id()));
    let status = Command::new("screencapture")
        .args(["-i", "-s"])
        .arg(&tmp)
        .status()
        .ok()?;
    if !status.success() || !tmp.exists() {
        let _ = fs::remove_file(&tmp);
        return None;
    }

    let langs = match lang {
        "ar" => "ar-SA,en-US",
        "fr" => "fr-FR,en-US",
        _ => "en-US,ar-SA",
    };
    let tmp_str = tmp
        .to_string_lossy()
        .replace('\\', "\\\\")
        .replace('"', "\\\"");

    // Try built-in macOS Vision framework via Swift (present with Xcode CLI tools / macOS SDK)
    let swift_script = format!(
        r#"
import Foundation
import Vision
import AppKit

guard let img = NSImage(contentsOfFile: "{tmp_str}"),
      let cg = img.cgImage(forProposedRect: nil, context: nil, hints: nil) else {{
    exit(1)
}}
let req = VNRecognizeTextRequest()
req.recognitionLevel = .accurate
req.usesLanguageCorrection = true
if #available(macOS 13.0, *) {{
    req.automaticallyDetectsLanguage = true
}} else {{
    req.recognitionLanguages = "{langs}".components(separatedBy: ",")
}}
let handler = VNImageRequestHandler(cgImage: cg, options: [:])
try handler.perform([req])
let text = (req.results ?? []).compactMap {{ $0.topCandidates(1).first?.string }}.joined(separator: "\n")
print(text)
"#
    );

    let vision_out = Command::new("swift")
        .args(["-e", &swift_script])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string());

    let text = if let Some(t) = vision_out {
        t
    } else {
        let tess_lang = match lang {
            "ar" => "ara+eng",
            "fr" => "fra+eng",
            _ => "eng+ara",
        };
        Command::new("tesseract")
            .arg(&tmp)
            .args(["stdout", "-l", tess_lang])
            .output()
            .ok()
            .filter(|o| o.status.success())
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
            .unwrap_or_default()
    };

    let _ = fs::remove_file(&tmp);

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

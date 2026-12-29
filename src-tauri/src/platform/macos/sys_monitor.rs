use std::process::Command;

/// Detect whether the frontmost macOS window is in native fullscreen on this display.
pub fn is_fullscreen_on_monitor(_mx: i32, _my: i32, _mw: i32, _mh: i32, own_pid: u32) -> bool {
    let script = format!(
        r#"tell application "System Events"
            set fp to first application process whose frontmost is true
            if unix id of fp is {own_pid} then return "false"
            try
                set w to front window of fp
                return (value of attribute "AXFullScreen" of w) as text
            on error
                return "false"
            end try
        end tell"#
    );
    Command::new("osascript")
        .args(["-e", &script])
        .output()
        .ok()
        .map(|o| {
            String::from_utf8_lossy(&o.stdout)
                .trim()
                .eq_ignore_ascii_case("true")
        })
        .unwrap_or(false)
}

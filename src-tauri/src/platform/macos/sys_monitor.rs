use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

static PERM_DENIED_UNTIL: Mutex<Option<Instant>> = Mutex::new(None);
static WARNED_NO_AX: AtomicBool = AtomicBool::new(false);

/// Detect whether the frontmost macOS window is in native fullscreen on the target monitor.
/// Includes a cooldown when Automation/Accessibility permission is denied so users aren't spammed.
pub fn is_fullscreen_on_monitor(mx: i32, my: i32, mw: i32, mh: i32, own_pid: u32) -> bool {
    {
        let guard = PERM_DENIED_UNTIL.lock().unwrap();
        if let Some(until) = *guard {
            if Instant::now() < until {
                return false;
            }
        }
    }

    let script = format!(
        r#"tell application "System Events"
            set fp to first application process whose frontmost is true
            if unix id of fp is {own_pid} then return "false"
            try
                set w to front window of fp
                set isFs to (value of attribute "AXFullScreen" of w) as boolean
                if not isFs then return "false"
                set p to position of w
                set s to size of w
                return "true," & (item 1 of p) & "," & (item 2 of p) & "," & (item 1 of s) & "," & (item 2 of s)
            on error
                return "false"
            end try
        end tell"#
    );

    let Ok(out) = Command::new("osascript").args(["-e", &script]).output() else {
        return false;
    };

    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr).to_lowercase();
        if stderr.contains("not allowed")
            || stderr.contains("assistive")
            || stderr.contains("-1719")
            || stderr.contains("-1743")
            || stderr.contains("1002")
        {
            *PERM_DENIED_UNTIL.lock().unwrap() = Some(Instant::now() + Duration::from_secs(60));
            if !WARNED_NO_AX.swap(true, Ordering::Relaxed) {
                eprintln!("[Pyra] Fullscreen auto-hide paused (grant Automation/Accessibility permission in System Settings).");
            }
        }
        return false;
    }

    let text = String::from_utf8_lossy(&out.stdout).trim().to_string();
    let Some(rest) = text.strip_prefix("true,") else {
        return false;
    };

    let nums: Vec<i32> = rest
        .split(',')
        .filter_map(|p| p.trim().parse::<f64>().ok().map(|v| v.round() as i32))
        .collect();
    if nums.len() >= 4 {
        let cx = nums[0] + nums[2] / 2;
        let cy = nums[1] + nums[3] / 2;
        cx >= mx && cx < mx + mw && cy >= my && cy < my + mh
    } else {
        true
    }
}

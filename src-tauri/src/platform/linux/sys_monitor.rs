use std::process::Command;

fn is_hyprland_fullscreen(own_pid: u32) -> Option<bool> {
    let out = Command::new("hyprctl")
        .args(["activewindow", "-j"])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let val: serde_json::Value = serde_json::from_slice(&out.stdout).ok()?;
    let pid = val.get("pid").and_then(|v| v.as_u64()).unwrap_or(0) as u32;
    if pid == own_pid {
        return Some(false);
    }
    let fs = val.get("fullscreen").and_then(|v| v.as_i64()).unwrap_or(0);
    Some(fs > 0)
}

fn is_x11_fullscreen(own_pid: u32) -> Option<bool> {
    let active_out = Command::new("xprop")
        .args(["-root", "_NET_ACTIVE_WINDOW"])
        .output()
        .ok()?;
    if !active_out.status.success() {
        return None;
    }
    let active_line = String::from_utf8_lossy(&active_out.stdout);
    let wid = active_line.split_whitespace().last()?.trim().to_string();
    if wid.is_empty() || wid == "0x0" {
        return Some(false);
    }
    let prop = Command::new("xprop")
        .args(["-id", &wid, "_NET_WM_STATE", "_NET_WM_PID"])
        .output()
        .ok()?;
    if !prop.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&prop.stdout);
    for line in text.lines() {
        if let Some(rest) = line.split("_NET_WM_PID").nth(1) {
            if let Some(num) = rest.split('=').nth(1) {
                if let Ok(pid) = num.trim().parse::<u32>() {
                    if pid == own_pid {
                        return Some(false);
                    }
                }
            }
        }
    }
    Some(text.contains("_NET_WM_STATE_FULLSCREEN"))
}

fn sway_node_has_focused_fullscreen(node: &serde_json::Value, own_pid: u32) -> Option<bool> {
    if node.get("focused").and_then(|v| v.as_bool()).unwrap_or(false) {
        let pid = node.get("pid").and_then(|v| v.as_u64()).unwrap_or(0) as u32;
        if pid == own_pid {
            return Some(false);
        }
        let fs = node
            .get("fullscreen_mode")
            .and_then(|v| v.as_i64())
            .unwrap_or(0);
        return Some(fs > 0);
    }
    for key in ["nodes", "floating_nodes"] {
        if let Some(arr) = node.get(key).and_then(|v| v.as_array()) {
            for child in arr {
                if let Some(res) = sway_node_has_focused_fullscreen(child, own_pid) {
                    return Some(res);
                }
            }
        }
    }
    None
}

fn is_sway_fullscreen(own_pid: u32) -> Option<bool> {
    let out = Command::new("swaymsg")
        .args(["-t", "get_tree"])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let val: serde_json::Value = serde_json::from_slice(&out.stdout).ok()?;
    sway_node_has_focused_fullscreen(&val, own_pid).or(Some(false))
}

/// Detect whether the focused Linux window is fullscreen (Hyprland / Sway / X11).
pub fn is_fullscreen_on_monitor(_mx: i32, _my: i32, _mw: i32, _mh: i32, own_pid: u32) -> bool {
    if std::env::var("HYPRLAND_INSTANCE_SIGNATURE").is_ok() {
        if let Some(fs) = is_hyprland_fullscreen(own_pid) {
            return fs;
        }
    }
    if std::env::var("SWAYSOCK").is_ok() {
        if let Some(fs) = is_sway_fullscreen(own_pid) {
            return fs;
        }
    }
    if std::env::var("DISPLAY").is_ok() {
        if let Some(fs) = is_x11_fullscreen(own_pid) {
            return fs;
        }
    }
    false
}

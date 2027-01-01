use crate::platform::common::MonitorRect;

/// On macOS, `lib.rs` enumerates monitors directly via Tauri's `available_monitors()`.
pub fn list_monitors() -> Vec<MonitorRect> {
    Vec::new()
}

/// Keep the floating capsule always on top across macOS Spaces and hidden from Dock/switcher.
pub fn configure_overlay_window(bar: &tauri::WebviewWindow, _no_activate: bool) {
    let _ = bar.set_always_on_top(true);
    let _ = bar.set_visible_on_all_workspaces(true);
    let _ = bar.set_skip_taskbar(true);
}

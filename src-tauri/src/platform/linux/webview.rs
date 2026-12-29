/// Read global pointer position via Tauri's cross-platform `cursor_position()` (works on X11;
/// on restricted Wayland compositors returns `None` and the webview's mouseenter/click IPC takes over).
pub fn get_cursor_pos(app: &tauri::AppHandle) -> Option<(i32, i32)> {
    let p = app.cursor_position().ok()?;
    Some((p.x.round() as i32, p.y.round() as i32))
}

/// Drag-state polling isn't exposed via a raw cross-platform API; OS DragDrop events handle expansion.
pub fn is_left_button_down() -> bool {
    false
}

/// WebView2-specific memory target hook (no-op on Linux WebKitGTK).
pub fn set_webview_memory_low(_bar: &tauri::WebviewWindow, _low: bool) {}

/// WebView2-specific suspend/resume hook (no-op on Linux WebKitGTK).
pub fn set_webview_suspended(_bar: &tauri::WebviewWindow, _suspend: bool) {}

/// WebView2-specific working-set trim (no-op on Linux).
pub fn trim_process_tree_working_set(_root_pid: u32) {}

/// Single-instance mutex guard (Windows-only for now).
pub fn acquire_single_instance() -> bool {
    true
}

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::PathBuf;
use std::sync::OnceLock;

/// Read global pointer position via Tauri's cross-platform `cursor_position()` (works on X11;
/// on restricted Wayland compositors returns `None` and the webview's mouseenter/click IPC takes over).
pub fn get_cursor_pos(app: &tauri::AppHandle) -> Option<(i32, i32)> {
    let p = app.cursor_position().ok()?;
    Some((p.x.round() as i32, p.y.round() as i32))
}

/// Drag-state polling isn't exposed via a raw cross-platform API; OS DragDrop events handle expansion,
/// and `WindowEvent::Focused(false)` dismisses Settings when clicking outside.
pub fn is_left_button_down() -> bool {
    false
}

/// WebView2-specific memory target hook (no-op on Linux WebKitGTK).
pub fn set_webview_memory_low(_bar: &tauri::WebviewWindow, _low: bool) {}

/// WebView2-specific suspend/resume hook (no-op on Linux WebKitGTK).
pub fn set_webview_suspended(_bar: &tauri::WebviewWindow, _suspend: bool) {}

/// WebView2-specific working-set trim (no-op on Linux).
pub fn trim_process_tree_working_set(_root_pid: u32) {}

struct InstanceLockGuard(PathBuf);

impl Drop for InstanceLockGuard {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

static INSTANCE_LOCK: OnceLock<InstanceLockGuard> = OnceLock::new();

fn lock_file_path() -> PathBuf {
    if let Ok(xdg) = std::env::var("XDG_RUNTIME_DIR") {
        let t = xdg.trim();
        if !t.is_empty() {
            return PathBuf::from(t).join("pyra.lock");
        }
    }
    let user = std::env::var("USER")
        .unwrap_or_else(|_| "user".into())
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-'))
        .collect::<String>();
    let suffix = if user.is_empty() { "user" } else { &user };
    std::env::temp_dir().join(format!("pyra-{suffix}.lock"))
}

fn pid_is_running_pyra(pid: u32) -> bool {
    if pid == 0 {
        return false;
    }
    let proc_dir = PathBuf::from(format!("/proc/{pid}"));
    if !proc_dir.is_dir() {
        return false;
    }
    if let Ok(comm) = fs::read_to_string(proc_dir.join("comm")) {
        if comm.to_lowercase().contains("pyra") {
            return true;
        }
    }
    if let Ok(cmdline) = fs::read(proc_dir.join("cmdline")) {
        if String::from_utf8_lossy(&cmdline)
            .to_lowercase()
            .contains("pyra")
        {
            return true;
        }
    }
    false
}

/// Prevent duplicate Pyra instances on Linux using a per-user lock file with stale-PID recovery.
pub fn acquire_single_instance() -> bool {
    let lock_path = lock_file_path();
    if let Some(parent) = lock_path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let my_pid = std::process::id();

    for _ in 0..2 {
        match OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&lock_path)
        {
            Ok(mut f) => {
                let _ = write!(f, "{my_pid}");
                let _ = INSTANCE_LOCK.set(InstanceLockGuard(lock_path));
                return true;
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                if let Ok(raw) = fs::read_to_string(&lock_path) {
                    if let Ok(existing_pid) = raw.trim().parse::<u32>() {
                        if existing_pid == my_pid {
                            return true;
                        }
                        if pid_is_running_pyra(existing_pid) {
                            return false;
                        }
                    }
                }
                // Stale lock from crash/killed process or reused PID — clear and retry.
                let _ = fs::remove_file(&lock_path);
            }
            Err(_) => return true,
        }
    }
    true
}

mod appbar;
mod media;
mod shelf;
mod sys_monitor;
mod tools;
mod webview;
mod windows_ctl;

pub use appbar::{configure_overlay_window, list_monitors};
pub use media::{get_media_info_with_thumb_key, media_action, sample_audio_levels, stop_audio_meter};
pub use shelf::{copy_file_to_clipboard, extract_thumbnail};
pub use sys_monitor::is_fullscreen_on_monitor;
pub use tools::{
    capture_screen_ocr, get_taskbar_color, is_autostart_enabled, pick_screen_color, set_autostart,
    take_screenshot,
};
pub use webview::{
    acquire_single_instance, get_cursor_pos, is_left_button_down, set_webview_memory_low,
    set_webview_suspended, trim_process_tree_working_set,
};
pub use windows_ctl::{open_target, open_target_ex, pick_local_path, resolve_dropped_path};

/// Check fullscreen status roughly every ~2s on Linux (55ms * 36 ticks) to keep CPU near zero.
pub const FS_CHECK_TICKS: u32 = 36;

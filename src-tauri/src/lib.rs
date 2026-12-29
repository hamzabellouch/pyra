mod config;
mod platform;
mod updater;

use config::{AppConfig, LayoutConfig};
use platform::{
    acquire_single_instance, build_shelf_item, cache_dir, cache_url_prefix, capture_screen_ocr,
    configure_overlay_window, copy_file_to_clipboard, extract_thumbnail, gc_image_cache,
    get_cursor_pos, get_media_info_with_thumb_key, get_taskbar_color, is_autostart_enabled,
    is_fullscreen_on_monitor, is_left_button_down, is_valid_cache_filename, list_monitors,
    load_shelf, media_action, migrate_data_url_to_cache, open_target, open_target_ex,
    pick_local_path, pick_screen_color, resolve_dropped_path, sample_audio_levels, save_shelf,
    set_autostart, set_webview_memory_low, set_webview_suspended, stop_audio_meter,
    take_screenshot as platform_take_screenshot, trim_process_tree_working_set, MediaInfo,
    MonitorRect, ShelfItem, TaskbarColor, FS_CHECK_TICKS,
};
use serde::Serialize;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tauri::image::Image;
use tauri::menu::{MenuBuilder, MenuItemBuilder};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{
    AppHandle, DragDropEvent, Emitter, Manager, PhysicalPosition, PhysicalSize, State, WindowEvent,
};
use tauri_plugin_global_shortcut::{Code, GlobalShortcutExt, Modifiers, Shortcut, ShortcutState};

fn detect_brand_key(url: &str) -> String {
    let u = url.to_lowercase();
    if u.contains("youtube.") || u.contains("youtu.be") {
        "youtube"
    } else if u.contains("mail.google.") {
        "gmail"
    } else if u.contains("google.") {
        "google"
    } else if u.contains("chatgpt.") || u.contains("openai.") {
        "chatgpt"
    } else if u.contains("claude.ai") {
        "claude"
    } else if u.contains("github.") {
        "github"
    } else if u.contains("x.com") || u.contains("twitter.com") {
        "x"
    } else if u.contains("whatsapp.") {
        "whatsapp"
    } else if u.contains("reddit.") {
        "reddit"
    } else if u.contains("t.me") || u.contains("telegram.") {
        "telegram"
    } else if u.contains("instagram.") {
        "instagram"
    } else if u.contains("facebook.") || u.contains("fb.com") {
        "facebook"
    } else if u.contains("spotify.") {
        "spotify"
    } else if u.contains("netflix.") {
        "netflix"
    } else if u.contains("notion.") {
        "notion"
    } else if u.contains("linkedin.") {
        "linkedin"
    } else {
        ""
    }
    .to_string()
}

/// Single fixed transparent canvas so CSS liquid morphing runs at silky 60-120fps
/// with zero Win32 HWND resize jitter! Click-through is toggled dynamically.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Stage {
    Peek,
    Capsule,
    Expanded,
    Settings,
}

impl Stage {
    fn as_str(self) -> &'static str {
        match self {
            Stage::Peek => "peek",
            Stage::Capsule => "capsule",
            Stage::Expanded => "expanded",
            Stage::Settings => "settings",
        }
    }
}

const CANVAS_PAD_X: f64 = 48.0;
const CANVAS_PAD_BOTTOM: f64 = 38.0;

struct AppState {
    config: Mutex<AppConfig>,
    config_version: AtomicU64,
    last_sent_config_version: AtomicU64,
    shelf: Mutex<Vec<ShelfItem>>,
    stage: Mutex<Stage>,
    media: Mutex<MediaInfo>,
    armed_for_expand: AtomicBool,
    capsule_revealed_at: Mutex<Option<Instant>>,
    last_inside_at: Mutex<Option<Instant>>,
    last_trim_at: Mutex<Option<Instant>>,
    pinned: AtomicBool,
    bar_hidden_by_user: AtomicBool,
    fullscreen_hidden: AtomicBool,
    peek_suspended: AtomicBool,
    peek_entered_at: Mutex<Option<Instant>>,
    timer_active: AtomicBool,
    webview_suspended: AtomicBool,
    webview_low_mem: AtomicBool,
    ignoring_cursor: AtomicBool,
    cached_scale_bits: AtomicU64,
    own_pid: u32,
}

fn gc_state_cache(cfg: &AppConfig, shelf: &[ShelfItem]) {
    let refs = cfg
        .quick_links
        .iter()
        .filter_map(|l| l.icon_data.as_deref())
        .chain(shelf.iter().filter_map(|s| s.thumbnail.as_deref()));
    gc_image_cache(refs);
}

fn update_webview_memory_level(bar: &tauri::WebviewWindow, state: &AppState, low: bool) {
    if state.webview_low_mem.swap(low, Ordering::Relaxed) != low {
        set_webview_memory_low(bar, low);
    }
}

#[derive(Debug, Clone, Serialize)]
struct MonitorInfoDto {
    index: usize,
    width: i32,
    height: i32,
    is_primary: bool,
}

#[derive(Debug, Clone, Serialize)]
struct AppMeta {
    version: String,
    config_path: String,
    cache_base: String,
    monitors: Vec<MonitorInfoDto>,
}

fn list_monitors_for_app(app: &AppHandle) -> Vec<MonitorRect> {
    let native = list_monitors();
    if !native.is_empty() {
        return native;
    }
    let primary_name = app
        .primary_monitor()
        .ok()
        .flatten()
        .and_then(|m| m.name().cloned());
    let mut list: Vec<MonitorRect> = app
        .available_monitors()
        .unwrap_or_default()
        .into_iter()
        .enumerate()
        .map(|(i, m)| {
            let pos = m.position();
            let sz = m.size();
            let is_primary = primary_name.as_ref().is_some_and(|pn| m.name() == Some(pn));
            MonitorRect {
                index: i,
                x: pos.x,
                y: pos.y,
                width: sz.width as i32,
                height: sz.height as i32,
                is_primary,
            }
        })
        .collect();
    list.sort_by_key(|m| !m.is_primary);
    for (i, m) in list.iter_mut().enumerate() {
        m.index = i;
    }
    list
}

fn pick_monitor(app: &AppHandle, idx: usize) -> MonitorRect {
    let monitors = list_monitors_for_app(app);
    if monitors.is_empty() {
        return MonitorRect {
            index: 0,
            x: 0,
            y: 0,
            width: 1280,
            height: 720,
            is_primary: true,
        };
    }
    monitors
        .get(idx)
        .cloned()
        .unwrap_or_else(|| monitors[0].clone())
}

fn get_monitors_dto(app: &AppHandle) -> Vec<MonitorInfoDto> {
    list_monitors_for_app(app)
        .into_iter()
        .map(|m| MonitorInfoDto {
            index: m.index,
            width: m.width,
            height: m.height,
            is_primary: m.is_primary,
        })
        .collect()
}

/// Logical canvas dimensions (constant across Peek/Capsule/Expanded for buttery liquid morphing).
fn canvas_size_logical(stage: Stage, cfg: &LayoutConfig) -> (f64, f64) {
    if stage == Stage::Settings {
        (520.0 + CANVAS_PAD_X, 470.0 + (cfg.top_offset as f64) + 20.0 + CANVAS_PAD_BOTTOM)
    } else {
        let w = (cfg.expanded_width.max(cfg.capsule_width) as f64) + CANVAS_PAD_X * 2.0;
        let h = (cfg.expanded_height.max(cfg.capsule_height) as f64)
            + (cfg.top_offset as f64)
            + CANVAS_PAD_BOTTOM;
        (w, h)
    }
}

fn effective_capsule_width(cfg: &LayoutConfig, media_active: bool) -> f64 {
    if cfg.show_media && media_active {
        // Give cover art + track title + animated wave bars comfortable Dynamic Island width
        (cfg.capsule_width as f64).max(264.0)
    } else {
        cfg.capsule_width as f64
    }
}

/// Exact visible shape hit-rect in physical screen coordinates for the active stage.
fn is_cursor_over_shape(
    app: &AppHandle,
    stage: Stage,
    cfg: &LayoutConfig,
    media_active: bool,
    mon: &MonitorRect,
    scale: f64,
) -> bool {
    let Some((pt_x, pt_y)) = get_cursor_pos(app) else {
        return false;
    };
    let cap_w = effective_capsule_width(cfg, media_active);
    let (lw, lh, ly, pad) = match stage {
        Stage::Peek => {
            let h = cfg.capsule_height as f64;
            let vis = (h * cfg.peek_visible_ratio as f64).round().max(9.0);
            (cap_w * 0.94, vis, 0.0, 5.0)
        }
        Stage::Capsule => (
            cap_w,
            cfg.capsule_height as f64,
            cfg.top_offset as f64,
            6.0,
        ),
        Stage::Expanded => (
            cfg.expanded_width as f64,
            cfg.expanded_height as f64,
            cfg.top_offset as f64,
            8.0,
        ),
        Stage::Settings => (460.0, 470.0, cfg.top_offset as f64, 10.0),
    };

    let pw = (lw * scale).round() as i32;
    let ph = (lh * scale).round() as i32;
    let px = mon.x + (mon.width - pw) / 2;
    let py = mon.y + (ly * scale).round() as i32;
    let pad_px = (pad * scale).round() as i32;

    pt_x >= px - pad_px
        && pt_x <= px + pw + pad_px
        && pt_y >= py - pad_px
        && pt_y <= py + ph + pad_px
}

fn sync_canvas_window(app: &AppHandle, state: &AppState, stage: Stage) {
    let cfg = state.config.lock().unwrap().layout();
    let Some(bar) = app.get_webview_window("bar") else {
        return;
    };
    let mon = pick_monitor(app, cfg.monitor_index);
    let scale = bar.scale_factor().unwrap_or(1.0);
    let (cw_l, ch_l) = canvas_size_logical(stage, &cfg);
    let cw = (cw_l * scale).round() as i32;
    let ch = (ch_l * scale).round() as i32;
    let cx = mon.x + (mon.width - cw) / 2;
    let cy = mon.y;

    let _ = bar.set_size(PhysicalSize::new(cw as u32, ch as u32));
    let _ = bar.set_position(PhysicalPosition::new(cx, cy));

    configure_overlay_window(&bar, stage != Stage::Settings);
    state.cached_scale_bits.store(scale.to_bits(), Ordering::Relaxed);
}

fn maybe_trim_working_set(state: &Arc<AppState>, min_interval_secs: u64) {
    let now = Instant::now();
    {
        let mut last = state.last_trim_at.lock().unwrap();
        if let Some(t) = *last {
            if now.duration_since(t) < Duration::from_secs(min_interval_secs) {
                return;
            }
        }
        *last = Some(now);
    }
    let pid = state.own_pid;
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(650));
        trim_process_tree_working_set(pid);
    });
}

fn apply_stage(app: &AppHandle, state: &Arc<AppState>, next: Stage, focus: bool) {
    let Some(bar) = app.get_webview_window("bar") else {
        return;
    };
    let prev = *state.stage.lock().unwrap();
    *state.stage.lock().unwrap() = next;

    // Only resize Win32 window when switching to/from Settings!
    // Peek <-> Capsule <-> Expanded morph purely in GPU-accelerated CSS at 60-120fps!
    if (prev == Stage::Settings) != (next == Stage::Settings) {
        sync_canvas_window(app, state, next);
        if next == Stage::Settings {
            state.ignoring_cursor.store(false, Ordering::Relaxed);
            let _ = bar.set_ignore_cursor_events(false);
        }
    }

    if next == Stage::Capsule {
        *state.capsule_revealed_at.lock().unwrap() = Some(Instant::now());
        state.armed_for_expand.store(false, Ordering::Relaxed);
        state.pinned.store(false, Ordering::Relaxed);
    } else if next == Stage::Expanded {
        state.armed_for_expand.store(false, Ordering::Relaxed);
        state.pinned.store(false, Ordering::Relaxed);
        *state.last_inside_at.lock().unwrap() = Some(Instant::now());
    } else if next == Stage::Peek {
        state.armed_for_expand.store(false, Ordering::Relaxed);
        state.pinned.store(false, Ordering::Relaxed);
        *state.capsule_revealed_at.lock().unwrap() = None;
        *state.peek_entered_at.lock().unwrap() = Some(Instant::now());
    } else if next == Stage::Settings {
        state.pinned.store(true, Ordering::Relaxed);
    }
    if next != Stage::Peek {
        *state.peek_entered_at.lock().unwrap() = None;
    }

    if state.bar_hidden_by_user.load(Ordering::Relaxed) {
        let _ = bar.hide();
        state.peek_suspended.store(false, Ordering::Relaxed);
        update_webview_memory_level(&bar, state, true);
        if !state.webview_suspended.swap(true, Ordering::Relaxed) {
            set_webview_suspended(&bar, true);
            maybe_trim_working_set(state, 5);
        }
        return;
    } else {
        state.peek_suspended.store(false, Ordering::Relaxed);
        if state.webview_suspended.swap(false, Ordering::Relaxed) {
            set_webview_suspended(&bar, false);
        }
        // Keep WebView2 in LOW memory target while tucked idle in Peek (instant hover wake-up).
        update_webview_memory_level(&bar, state, next == Stage::Peek);
        let _ = bar.show();
        if focus {
            let _ = bar.set_focus();
        }
    }

    // Only serialize & send full AppConfig (with shortcut icons) when it actually changed!
    let cur_ver = state.config_version.load(Ordering::Relaxed);
    let last_ver = state.last_sent_config_version.load(Ordering::Relaxed);
    let mut obj = serde_json::json!({
        "stage": next.as_str(),
    });
    if cur_ver != last_ver {
        state.last_sent_config_version.store(cur_ver, Ordering::Relaxed);
        obj["config"] = serde_json::to_value(state.config.lock().unwrap().clone()).unwrap_or_default();
    }
    if next == Stage::Settings {
        obj["meta"] = serde_json::to_value(AppMeta {
            version: app.package_info().version.to_string(),
            config_path: AppConfig::config_path().to_string_lossy().to_string(),
            cache_base: cache_url_prefix().to_string(),
            monitors: get_monitors_dto(app),
        })
        .unwrap_or_default();
    }
    let _ = bar.emit("stage:changed", obj);
}

#[tauri::command]
fn get_config(state: State<'_, Arc<AppState>>) -> AppConfig {
    state.config.lock().unwrap().clone()
}

#[tauri::command]
fn get_meta(app: AppHandle) -> AppMeta {
    AppMeta {
        version: app.package_info().version.to_string(),
        config_path: AppConfig::config_path().to_string_lossy().to_string(),
        cache_base: cache_url_prefix().to_string(),
        monitors: get_monitors_dto(&app),
    }
}

#[tauri::command]
fn set_timer_active(state: State<'_, Arc<AppState>>, active: bool) {
    state.timer_active.store(active, Ordering::Relaxed);
    if active && state.peek_suspended.swap(false, Ordering::Relaxed) {
        state.webview_suspended.store(false, Ordering::Relaxed);
    }
}

#[tauri::command]
async fn check_update(app: AppHandle) -> Result<updater::UpdateCheckResult, String> {
    let current = app.package_info().version.to_string();
    tauri::async_runtime::spawn_blocking(move || updater::check_for_update(&current))
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn install_update(app: AppHandle) -> Result<(), String> {
    let current = app.package_info().version.to_string();
    let res =
        tauri::async_runtime::spawn_blocking(move || updater::download_and_apply_update(&current))
            .await
            .map_err(|e| e.to_string())?;
    if res.is_ok() {
        app.exit(0);
    }
    res
}

#[tauri::command]
fn get_media(state: State<'_, Arc<AppState>>) -> MediaInfo {
    // Never run blocking WinRT SMTC `.get()` calls on the STA main/UI thread!
    // The dedicated MTA media thread continuously updates `state.media` and emits `media:updated`.
    state.media.lock().unwrap().clone()
}

#[tauri::command]
async fn media_control(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    action: String,
    position_ms: Option<u64>,
) -> Result<MediaInfo, String> {
    let m = tauri::async_runtime::spawn_blocking(move || media_action(&action, position_ms))
        .await
        .map_err(|e| e.to_string())?;
    *state.media.lock().unwrap() = m.clone();
    let _ = app.emit("media:updated", &m);
    Ok(m)
}

#[tauri::command]
fn save_config(app: AppHandle, state: State<'_, Arc<AppState>>, mut config: AppConfig) -> AppConfig {
    config.sanitize();
    let _ = config.save();
    *state.config.lock().unwrap() = config.clone();
    {
        let s = state.shelf.lock().unwrap();
        gc_state_cache(&config, &s);
    }
    let ver = state.config_version.fetch_add(1, Ordering::Relaxed) + 1;
    state.last_sent_config_version.store(ver, Ordering::Relaxed);
    let curr = *state.stage.lock().unwrap();
    sync_canvas_window(&app, &state, curr);
    let _ = app.emit("config:updated", &config);
    config
}

#[tauri::command]
fn morph_enter(app: AppHandle, state: State<'_, Arc<AppState>>) {
    *state.last_inside_at.lock().unwrap() = Some(Instant::now());
    let curr = *state.stage.lock().unwrap();
    match curr {
        Stage::Peek => {
            state.armed_for_expand.store(false, Ordering::Relaxed);
            apply_stage(&app, &state, Stage::Capsule, false);
        }
        Stage::Capsule => {
            if state.armed_for_expand.load(Ordering::Relaxed) {
                state.armed_for_expand.store(false, Ordering::Relaxed);
                apply_stage(&app, &state, Stage::Expanded, false);
            } else {
                *state.capsule_revealed_at.lock().unwrap() = Some(Instant::now());
            }
        }
        Stage::Expanded | Stage::Settings => {}
    }
}

#[tauri::command]
fn morph_click(app: AppHandle, state: State<'_, Arc<AppState>>) {
    let curr = *state.stage.lock().unwrap();
    match curr {
        Stage::Peek => {
            state.armed_for_expand.store(false, Ordering::Relaxed);
            apply_stage(&app, &state, Stage::Capsule, false);
        }
        Stage::Capsule => {
            state.armed_for_expand.store(false, Ordering::Relaxed);
            apply_stage(&app, &state, Stage::Expanded, true);
        }
        Stage::Expanded => {
            state.armed_for_expand.store(false, Ordering::Relaxed);
            apply_stage(&app, &state, Stage::Capsule, false);
        }
        Stage::Settings => {}
    }
}

#[tauri::command]
fn set_stage(app: AppHandle, state: State<'_, Arc<AppState>>, stage: String) {
    let next = match stage.as_str() {
        "peek" => Stage::Peek,
        "capsule" => Stage::Capsule,
        "expanded" => Stage::Expanded,
        "settings" => Stage::Settings,
        _ => Stage::Capsule,
    };
    apply_stage(&app, &state, next, next == Stage::Settings);
}

#[tauri::command]
fn set_pinned(state: State<'_, Arc<AppState>>, pinned: bool) {
    state.pinned.store(pinned, Ordering::Relaxed);
    if pinned {
        *state.last_inside_at.lock().unwrap() = Some(Instant::now());
    }
}

#[tauri::command]
fn open_url_or_app(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    target: String,
    args: Option<String>,
    working_dir: Option<String>,
) {
    open_target_ex(
        &target,
        args.as_deref().unwrap_or(""),
        working_dir.as_deref().unwrap_or(""),
    );
    state.pinned.store(false, Ordering::Relaxed);
    state.armed_for_expand.store(false, Ordering::Relaxed);
    apply_stage(&app, &state, Stage::Capsule, false);
}

#[tauri::command]
fn open_config_folder() {
    let path = AppConfig::config_path();
    if let Some(parent) = path.parent() {
        open_target(&parent.to_string_lossy());
    }
}

#[tauri::command]
async fn pick_shortcut_path(state: State<'_, Arc<AppState>>, folder: bool) -> Result<Option<String>, String> {
    let st = state.inner().clone();
    st.pinned.store(true, Ordering::Relaxed);
    let res = tauri::async_runtime::spawn_blocking(move || pick_local_path(folder))
        .await
        .map_err(|e| e.to_string())?;
    *st.last_inside_at.lock().unwrap() = Some(Instant::now());
    Ok(res)
}

#[tauri::command]
fn quit_app(app: AppHandle) {
    app.exit(0);
}

#[tauri::command]
async fn take_screenshot(app: AppHandle, state: State<'_, Arc<AppState>>) -> Result<(), String> {
    let st = state.inner().clone();
    st.pinned.store(false, Ordering::Relaxed);
    apply_stage(&app, &st, Stage::Peek, false);
    tauri::async_runtime::spawn_blocking(|| {
        std::thread::sleep(Duration::from_millis(180));
        platform_take_screenshot();
    })
    .await
    .map_err(|e| e.to_string())
}

#[tauri::command]
fn get_autostart() -> bool {
    is_autostart_enabled()
}

#[tauri::command]
fn set_autostart_enabled(enabled: bool) -> bool {
    set_autostart(enabled);
    is_autostart_enabled()
}

#[tauri::command]
fn read_taskbar_color() -> TaskbarColor {
    get_taskbar_color()
}

#[tauri::command]
fn start_color_picker(app: AppHandle, state: State<'_, Arc<AppState>>) {
    let st = state.inner().clone();
    let handle = app.clone();
    st.pinned.store(false, Ordering::Relaxed);
    apply_stage(&handle, &st, Stage::Peek, false);
    std::thread::spawn(move || {
        // Give the capsule time to finish retracting before taking the screen snapshot
        std::thread::sleep(Duration::from_millis(180));
        let picked = pick_screen_color();
        apply_stage(&handle, &st, Stage::Capsule, false);
        if let Some(hex) = picked {
            let _ = handle.emit(
                "tool:toast",
                serde_json::json!({ "kind": "color", "value": hex }),
            );
        }
    });
}

#[tauri::command]
fn run_ocr_picker(app: AppHandle, state: State<'_, Arc<AppState>>) {
    let st = state.inner().clone();
    let handle = app.clone();
    let lang = st.config.lock().unwrap().language.clone();
    st.pinned.store(false, Ordering::Relaxed);
    apply_stage(&handle, &st, Stage::Peek, false);
    std::thread::spawn(move || {
        // Give the capsule time to finish retracting before freezing the screen
        std::thread::sleep(Duration::from_millis(180));
        let res = capture_screen_ocr(&lang);
        apply_stage(&handle, &st, Stage::Capsule, false);
        if let Some(ref r) = res {
            let _ = handle.emit(
                "tool:toast",
                serde_json::json!({ "kind": "ocr", "ok": r.ok, "value": r.message }),
            );
        }
    });
}

#[tauri::command]
fn get_shelf(state: State<'_, Arc<AppState>>) -> Vec<ShelfItem> {
    state.shelf.lock().unwrap().clone()
}

#[tauri::command]
fn remove_shelf_item(app: AppHandle, state: State<'_, Arc<AppState>>, path: String) -> Vec<ShelfItem> {
    let cfg_copy;
    let updated = {
        let mut s = state.shelf.lock().unwrap();
        s.retain(|it| !it.path.eq_ignore_ascii_case(&path));
        save_shelf(&s);
        cfg_copy = state.config.lock().unwrap().clone();
        s.clone()
    };
    gc_state_cache(&cfg_copy, &updated);
    let _ = app.emit("shelf:updated", &updated);
    updated
}

#[tauri::command]
fn copy_shelf_file(app: AppHandle, path: String) -> bool {
    let ok = copy_file_to_clipboard(&path);
    if ok {
        let _ = app.emit(
            "tool:toast",
            serde_json::json!({ "kind": "file_copied", "ok": true, "value": "" }),
        );
    }
    ok
}

#[tauri::command]
fn start_shelf_drag(app: AppHandle, state: State<'_, Arc<AppState>>, path: String) {
    let p = std::path::PathBuf::from(&path);
    if !p.exists() {
        return;
    }
    let st = state.inner().clone();
    let app_cb = app.clone();
    let p_clone = p.clone();
    let path_for_remove = path.clone();
    st.pinned.store(true, Ordering::Relaxed);
    let _ = app.run_on_main_thread(move || {
        if let Some(bar) = app_cb.get_webview_window("bar") {
            let preview = drag::Image::Raw(include_bytes!("../icons/128x128.png").to_vec());
            let item = drag::DragItem::Files(vec![p_clone]);
            let st_done = Arc::clone(&st);
            let app_done = app_cb.clone();
            let on_done = move |result, _pos| {
                // Remove from File Shelf automatically ONLY when successfully dropped elsewhere!
                if matches!(result, drag::DragResult::Dropped) {
                    let updated = {
                        let mut s = st_done.shelf.lock().unwrap();
                        s.retain(|it| !it.path.eq_ignore_ascii_case(&path_for_remove));
                        save_shelf(&s);
                        s.clone()
                    };
                    let _ = app_done.emit("shelf:updated", &updated);
                }
                st_done.pinned.store(false, Ordering::Relaxed);
                *st_done.last_inside_at.lock().unwrap() = Some(Instant::now());
            };
            let opts = drag::Options {
                skip_animatation_on_cancel_or_failure: false,
                mode: drag::DragMode::Copy,
            };
            #[cfg(target_os = "linux")]
            {
                if let Ok(gtk_win) = bar.gtk_window() {
                    let _ = drag::start_drag(&gtk_win, item, preview, on_done, opts);
                } else {
                    st.pinned.store(false, Ordering::Relaxed);
                }
            }
            #[cfg(not(target_os = "linux"))]
            {
                let _ = drag::start_drag(&bar, item, preview, on_done, opts);
            }
        } else {
            st.pinned.store(false, Ordering::Relaxed);
        }
    });
}

pub fn run() {
    if !acquire_single_instance() {
        return;
    }

    let mut initial_cfg = AppConfig::load();
    let mut cfg_migrated = false;
    if !initial_cfg.autostart_initialized {
        set_autostart(true);
        initial_cfg.autostart_initialized = true;
        cfg_migrated = true;
    }
    for link in &mut initial_cfg.quick_links {
        if let Some(ref data) = link.icon_data {
            if let Some(cached_ref) = migrate_data_url_to_cache(data) {
                link.icon_data = Some(cached_ref);
                cfg_migrated = true;
            }
        }
    }
    if cfg_migrated {
        let _ = initial_cfg.save();
    }

    let mut initial_shelf = load_shelf();
    let mut shelf_migrated = false;
    for item in &mut initial_shelf {
        if let Some(ref data) = item.thumbnail {
            if let Some(cached_ref) = migrate_data_url_to_cache(data) {
                item.thumbnail = Some(cached_ref);
                shelf_migrated = true;
            }
        }
    }
    if shelf_migrated {
        save_shelf(&initial_shelf);
    }
    gc_state_cache(&initial_cfg, &initial_shelf);

    let state = Arc::new(AppState {
        config: Mutex::new(initial_cfg),
        config_version: AtomicU64::new(1),
        last_sent_config_version: AtomicU64::new(1),
        shelf: Mutex::new(initial_shelf),
        stage: Mutex::new(Stage::Peek),
        media: Mutex::new(MediaInfo::default()),
        armed_for_expand: AtomicBool::new(false),
        capsule_revealed_at: Mutex::new(None),
        last_inside_at: Mutex::new(None),
        last_trim_at: Mutex::new(None),
        pinned: AtomicBool::new(false),
        bar_hidden_by_user: AtomicBool::new(false),
        fullscreen_hidden: AtomicBool::new(false),
        peek_suspended: AtomicBool::new(false),
        peek_entered_at: Mutex::new(Some(Instant::now())),
        timer_active: AtomicBool::new(false),
        webview_suspended: AtomicBool::new(false),
        webview_low_mem: AtomicBool::new(false),
        ignoring_cursor: AtomicBool::new(true),
        cached_scale_bits: AtomicU64::new(1.0_f64.to_bits()),
        own_pid: std::process::id(),
    });

    let state_for_setup = Arc::clone(&state);

    tauri::Builder::default()
        .register_uri_scheme_protocol("pyra-cache", |_ctx, req| {
            let raw_path = req.uri().path().trim_start_matches('/');
            let response = if is_valid_cache_filename(raw_path) {
                let file_path = cache_dir().join(raw_path);
                if let Ok(bytes) = std::fs::read(&file_path) {
                    let mime = if raw_path.ends_with(".svg") {
                        "image/svg+xml"
                    } else if raw_path.ends_with(".jpg") {
                        "image/jpeg"
                    } else if raw_path.ends_with(".webp") {
                        "image/webp"
                    } else if raw_path.ends_with(".gif") {
                        "image/gif"
                    } else {
                        "image/png"
                    };
                    tauri::http::Response::builder()
                        .status(200)
                        .header("Content-Type", mime)
                        .header("Cache-Control", "no-store")
                        .body(bytes)
                } else {
                    tauri::http::Response::builder().status(404).body(Vec::new())
                }
            } else {
                tauri::http::Response::builder().status(400).body(Vec::new())
            };
            response.unwrap_or_else(|_| {
                tauri::http::Response::builder()
                    .status(500)
                    .body(Vec::new())
                    .unwrap()
            })
        })
        .manage(state)
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .invoke_handler(tauri::generate_handler![
            get_config,
            get_meta,
            check_update,
            install_update,
            get_media,
            media_control,
            save_config,
            morph_enter,
            morph_click,
            set_stage,
            set_pinned,
            set_timer_active,
            open_url_or_app,
            pick_shortcut_path,
            open_config_folder,
            take_screenshot,
            get_autostart,
            set_autostart_enabled,
            read_taskbar_color,
            start_color_picker,
            run_ocr_picker,
            get_shelf,
            remove_shelf_item,
            copy_shelf_file,
            start_shelf_drag,
            quit_app,
        ])
        .setup(move |app| {
            let handle = app.handle().clone();
            sync_canvas_window(&handle, &state_for_setup, Stage::Peek);
            if let Some(bar) = app.get_webview_window("bar") {
                let _ = bar.set_ignore_cursor_events(true);
                update_webview_memory_level(&bar, &state_for_setup, true);
            }
            apply_stage(&handle, &state_for_setup, Stage::Peek, false);

            // Native OS Drag & Drop directly onto Pyra (handles desktop .lnk, .url, .exe, files, folders!)
            if let Some(bar) = app.get_webview_window("bar") {
                let st_dd = Arc::clone(&state_for_setup);
                let h_dd = handle.clone();
                bar.on_window_event(move |event| {
                    if let WindowEvent::DragDrop(dd) = event {
                        match dd {
                            DragDropEvent::Enter { .. } => {
                                st_dd.pinned.store(true, Ordering::Relaxed);
                                *st_dd.last_inside_at.lock().unwrap() = Some(Instant::now());
                                let curr = *st_dd.stage.lock().unwrap();
                                if curr != Stage::Expanded && curr != Stage::Settings {
                                    apply_stage(&h_dd, &st_dd, Stage::Expanded, false);
                                }
                                let _ = h_dd.emit("drag:state", true);
                            }
                            DragDropEvent::Over { .. } => {
                                *st_dd.last_inside_at.lock().unwrap() = Some(Instant::now());
                            }
                            DragDropEvent::Leave => {
                                st_dd.pinned.store(false, Ordering::Relaxed);
                                *st_dd.last_inside_at.lock().unwrap() = Some(Instant::now());
                                let _ = h_dd.emit("drag:state", false);
                            }
                            DragDropEvent::Drop { paths, .. } => {
                                st_dd.pinned.store(false, Ordering::Relaxed);
                                *st_dd.last_inside_at.lock().unwrap() = Some(Instant::now());
                                let _ = h_dd.emit("drag:state", false);

                                // Smart drop routing:
                                // - .lnk / .url / .exe -> Shortcuts tab (with full args + working_dir!)
                                // - Videos, images, audio, docs, all other files -> File Shelf (with real Windows thumbnail!)
                                let mut added_shortcut_name: Option<String> = None;
                                let mut added_shortcut_count: usize = 0;
                                let mut added_shelf_name: Option<String> = None;
                                let mut added_shelf_count: usize = 0;
                                let mut already_exists = false;

                                let mut shortcut_paths = Vec::new();
                                let mut shelf_paths = Vec::new();
                                for p in paths {
                                    let ext = p
                                        .extension()
                                        .map(|e| e.to_string_lossy().to_lowercase())
                                        .unwrap_or_default();
                                    if matches!(
                                        ext.as_str(),
                                        "lnk" | "url" | "exe" | "app" | "webloc" | "desktop"
                                            | "appimage"
                                    ) {
                                        shortcut_paths.push(p.clone());
                                    } else {
                                        shelf_paths.push(p.clone());
                                    }
                                }

                                if !shortcut_paths.is_empty() {
                                    let updated_cfg = {
                                        let mut cfg = st_dd.config.lock().unwrap();
                                        for p in &shortcut_paths {
                                            if let Some(resolved) = resolve_dropped_path(p) {
                                                let dup = cfg.quick_links.iter().any(|l| {
                                                    l.target.eq_ignore_ascii_case(&resolved.target)
                                                        && l.args.eq_ignore_ascii_case(&resolved.args)
                                                });
                                                if dup {
                                                    already_exists = true;
                                                    continue;
                                                }
                                                let icon = if resolved.kind == "url" {
                                                    detect_brand_key(&resolved.target)
                                                } else if let Some(idx) = resolved.args.find("--app=") {
                                                    let url_part = resolved.args[idx + 6..]
                                                        .split_whitespace()
                                                        .next()
                                                        .unwrap_or("")
                                                        .trim_matches('"');
                                                    detect_brand_key(url_part)
                                                } else {
                                                    detect_brand_key(&resolved.name)
                                                };
                                                let name = resolved.name.clone();
                                                // Extract the EXACT real desktop icon shown on Windows and store it in cache/!
                                                let icon_data = extract_thumbnail(p)
                                                    .or_else(|| {
                                                        if resolved.kind != "url" {
                                                            extract_thumbnail(std::path::Path::new(&resolved.target))
                                                        } else {
                                                            None
                                                        }
                                                    })
                                                    .map(|raw| migrate_data_url_to_cache(&raw).unwrap_or(raw));
                                                cfg.quick_links.push(config::QuickLink {
                                                    name: resolved.name,
                                                    target: resolved.target,
                                                    args: resolved.args,
                                                    working_dir: resolved.working_dir,
                                                    kind: resolved.kind,
                                                    icon,
                                                    icon_data,
                                                    color: String::new(),
                                                });
                                                added_shortcut_name = Some(name);
                                                added_shortcut_count += 1;
                                            }
                                        }
                                        if added_shortcut_count > 0 {
                                            let _ = cfg.save();
                                        }
                                        cfg.clone()
                                    };
                                    if added_shortcut_count > 0 {
                                        let ver = st_dd.config_version.fetch_add(1, Ordering::Relaxed) + 1;
                                        st_dd.last_sent_config_version.store(ver, Ordering::Relaxed);
                                        let _ = h_dd.emit("config:updated", &updated_cfg);
                                    }
                                }

                                if !shelf_paths.is_empty() {
                                    let mut new_items = Vec::new();
                                    for p in &shelf_paths {
                                        if let Some(it) = build_shelf_item(p) {
                                            new_items.push(it);
                                        }
                                    }
                                    let updated_shelf = {
                                        let mut s = st_dd.shelf.lock().unwrap();
                                        for it in new_items {
                                            if s.iter().any(|x| x.path.eq_ignore_ascii_case(&it.path)) {
                                                already_exists = true;
                                                continue;
                                            }
                                            added_shelf_name = Some(it.name.clone());
                                            added_shelf_count += 1;
                                            s.insert(0, it);
                                        }
                                        if added_shelf_count > 0 {
                                            save_shelf(&s);
                                        }
                                        s.clone()
                                    };
                                    if added_shelf_count > 0 {
                                        let _ = h_dd.emit("shelf:updated", &updated_shelf);
                                    }
                                }

                                if added_shelf_count > 0 {
                                    let label = if added_shelf_count == 1 {
                                        added_shelf_name.unwrap_or_default()
                                    } else {
                                        format!("{added_shelf_count}")
                                    };
                                    let _ = h_dd.emit(
                                        "tool:toast",
                                        serde_json::json!({
                                            "kind": "shelf_added",
                                            "ok": true,
                                            "value": label
                                        }),
                                    );
                                } else if added_shortcut_count > 0 {
                                    let label = if added_shortcut_count == 1 {
                                        added_shortcut_name.unwrap_or_default()
                                    } else {
                                        format!("{added_shortcut_count}")
                                    };
                                    let _ = h_dd.emit(
                                        "tool:toast",
                                        serde_json::json!({
                                            "kind": "added",
                                            "ok": true,
                                            "value": label
                                        }),
                                    );
                                } else if already_exists {
                                    let _ = h_dd.emit(
                                        "tool:toast",
                                        serde_json::json!({
                                            "kind": "exists",
                                            "ok": false,
                                            "value": ""
                                        }),
                                    );
                                }
                            }
                            _ => {}
                        }
                    }
                });
            }

            // System Tray menu
            let show_item = MenuItemBuilder::with_id("show", "Show / Collapse Capsule").build(app)?;
            let settings_item = MenuItemBuilder::with_id("settings", "Settings").build(app)?;
            let folder_item = MenuItemBuilder::with_id("folder", "Open Portable Folder").build(app)?;
            let quit_item = MenuItemBuilder::with_id("quit", "Quit Pyra").build(app)?;
            let menu = MenuBuilder::new(app)
                .items(&[&show_item, &settings_item, &folder_item, &quit_item])
                .build()?;

            let icon_bytes = include_bytes!("../icons/32x32.png");
            let tray_icon = Image::from_bytes(icon_bytes).expect("valid tray icon png");

            let st_tray = Arc::clone(&state_for_setup);
            TrayIconBuilder::new()
                .icon(tray_icon)
                .tooltip("Pyra")
                .menu(&menu)
                .on_menu_event(move |app, event| match event.id().as_ref() {
                    "show" => {
                        let curr = *st_tray.stage.lock().unwrap();
                        let next = if curr == Stage::Peek {
                            Stage::Capsule
                        } else {
                            Stage::Peek
                        };
                        apply_stage(app, &st_tray, next, false);
                    }
                    "settings" => apply_stage(app, &st_tray, Stage::Settings, true),
                    "folder" => {
                        let path = AppConfig::config_path();
                        if let Some(parent) = path.parent() {
                            open_target(&parent.to_string_lossy());
                        }
                    }
                    "quit" => {
                        app.exit(0);
                    }
                    _ => {}
                })
                .on_tray_icon_event(|tray, event| {
                    if let TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        ..
                    } = event
                    {
                        let app = tray.app_handle();
                        let st = app.state::<Arc<AppState>>();
                        let curr = *st.stage.lock().unwrap();
                        let next = if curr == Stage::Expanded {
                            Stage::Peek
                        } else {
                            Stage::Expanded
                        };
                        apply_stage(app, &st, next, next == Stage::Expanded);
                    }
                })
                .build(app)?;

            // Global shortcuts: Alt+Space (expand/collapse), Ctrl+Alt+M (hide/show completely)
            let toggle_expand = Shortcut::new(Some(Modifiers::ALT), Code::Space);
            let toggle_hide = Shortcut::new(Some(Modifiers::CONTROL | Modifiers::ALT), Code::KeyM);
            let st_sc = Arc::clone(&state_for_setup);
            let _ = app.global_shortcut().on_shortcut(toggle_expand, move |app, _sc, ev| {
                if ev.state == ShortcutState::Pressed {
                    let curr = *st_sc.stage.lock().unwrap();
                    let next = if curr == Stage::Expanded || curr == Stage::Settings {
                        Stage::Capsule
                    } else {
                        Stage::Expanded
                    };
                    apply_stage(app, &st_sc, next, next == Stage::Expanded);
                }
            });
            let st_sc2 = Arc::clone(&state_for_setup);
            let _ = app.global_shortcut().on_shortcut(toggle_hide, move |app, _sc, ev| {
                if ev.state == ShortcutState::Pressed {
                    let curr = st_sc2.bar_hidden_by_user.load(Ordering::Relaxed);
                    st_sc2.bar_hidden_by_user.store(!curr, Ordering::Relaxed);
                    let stg = *st_sc2.stage.lock().unwrap();
                    apply_stage(app, &st_sc2, stg, false);
                }
            });

            // Adaptive cursor + dynamic click-through + 30s stay watcher
            let bg_app = handle.clone();
            let bg_state = Arc::clone(&state_for_setup);
            std::thread::spawn(move || {
                let mut was_fullscreen = false;
                let mut was_in_settings = false;
                let mut settings_prev_lmb = true;
                let mut tick: u32 = 0;
                let mut cached_mon_idx: usize = usize::MAX;
                let mut cached_mon = pick_monitor(&bg_app, 0);
                let mut bar_opt = bg_app.get_webview_window("bar");
                loop {
                    tick = tick.wrapping_add(1);
                    let user_hidden = bg_state.bar_hidden_by_user.load(Ordering::Relaxed);
                    if user_hidden {
                        std::thread::sleep(Duration::from_millis(200));
                        continue;
                    }

                    if bar_opt.is_none() {
                        bar_opt = bg_app.get_webview_window("bar");
                    }

                    let cfg = bg_state.config.lock().unwrap().layout();
                    if tick == 1 || tick % 20 == 0 || cfg.monitor_index != cached_mon_idx {
                        cached_mon_idx = cfg.monitor_index;
                        cached_mon = pick_monitor(&bg_app, cfg.monitor_index);
                    }
                    let mon = &cached_mon;

                    // Fullscreen auto-hide check (platform-tuned cadence)
                    if tick % FS_CHECK_TICKS == 0 {
                        if cfg.auto_hide_fullscreen {
                            let is_fs = is_fullscreen_on_monitor(
                                mon.x,
                                mon.y,
                                mon.width,
                                mon.height,
                                bg_state.own_pid,
                            );
                                if is_fs != was_fullscreen {
                                was_fullscreen = is_fs;
                                bg_state.fullscreen_hidden.store(is_fs, Ordering::Relaxed);
                                if let Some(ref bar) = bar_opt {
                                    if is_fs {
                                        let _ = bar.hide();
                                        bg_state.peek_suspended.store(false, Ordering::Relaxed);
                                        update_webview_memory_level(bar, &bg_state, true);
                                        if !bg_state.webview_suspended.swap(true, Ordering::Relaxed) {
                                            set_webview_suspended(bar, true);
                                            maybe_trim_working_set(&bg_state, 5);
                                        }
                                    } else {
                                        bg_state.peek_suspended.store(false, Ordering::Relaxed);
                                        if bg_state.webview_suspended.swap(false, Ordering::Relaxed) {
                                            set_webview_suspended(bar, false);
                                        }
                                        apply_stage(&bg_app, &bg_state, Stage::Peek, false);
                                    }
                                }
                            }
                        } else if was_fullscreen {
                            was_fullscreen = false;
                            bg_state.fullscreen_hidden.store(false, Ordering::Relaxed);
                            let stg = *bg_state.stage.lock().unwrap();
                            apply_stage(&bg_app, &bg_state, stg, false);
                        }
                    }

                    // While hidden behind fullscreen, do zero cursor hit-testing or stage churn.
                    if was_fullscreen {
                        std::thread::sleep(Duration::from_millis(100));
                        continue;
                    }

                    let curr = *bg_state.stage.lock().unwrap();
                    let scale = f64::from_bits(bg_state.cached_scale_bits.load(Ordering::Relaxed));
                    let media_active = bg_state.media.lock().unwrap().active;
                    let timer_on = bg_state.timer_active.load(Ordering::Relaxed);
                    let cursor_pos = get_cursor_pos(&bg_app);
                    let over = is_cursor_over_shape(&bg_app, curr, &cfg, media_active, mon, scale);

                    // Idle Peek suspend & proactive wake-up when cursor approaches the top edge (y <= mon.y + 48)
                    if curr == Stage::Peek {
                        let near_top = matches!(cursor_pos, Some((_, py)) if py <= mon.y + 48);
                        if bg_state.peek_suspended.load(Ordering::Relaxed) {
                            if near_top || over || media_active || timer_on {
                                bg_state.peek_suspended.store(false, Ordering::Relaxed);
                                if bg_state.webview_suspended.swap(false, Ordering::Relaxed) {
                                    if let Some(ref bar) = bar_opt {
                                        set_webview_suspended(bar, false);
                                    }
                                }
                                *bg_state.peek_entered_at.lock().unwrap() = Some(Instant::now());
                            }
                        } else if !near_top && !over && !media_active && !timer_on {
                            let idle_for = bg_state
                                .peek_entered_at
                                .lock()
                                .unwrap()
                                .map(|t| t.elapsed())
                                .unwrap_or_default();
                            if idle_for >= Duration::from_secs(20) {
                                if let Some(ref bar) = bar_opt {
                                    update_webview_memory_level(bar, &bg_state, true);
                                    bg_state.peek_suspended.store(true, Ordering::Relaxed);
                                    if !bg_state.webview_suspended.swap(true, Ordering::Relaxed) {
                                        set_webview_suspended(bar, true);
                                    }
                                    maybe_trim_working_set(&bg_state, 60);
                                }
                            }
                        }
                    }

                    // Dynamically toggle click-through on transparent empty canvas space
                    if curr != Stage::Settings {
                        let should_ignore = !over && !bg_state.pinned.load(Ordering::Relaxed);
                        if bg_state.ignoring_cursor.swap(should_ignore, Ordering::Relaxed)
                            != should_ignore
                        {
                            if let Some(ref bar) = bar_opt {
                                let _ = bar.set_ignore_cursor_events(should_ignore);
                            }
                        }
                    }

                    match curr {
                        Stage::Peek => {
                            if over {
                                *bg_state.last_inside_at.lock().unwrap() = Some(Instant::now());
                                bg_state.armed_for_expand.store(false, Ordering::Relaxed);
                                // If user is dragging an icon (LMB held), jump straight to wide drop rectangle!
                                if is_left_button_down() {
                                    apply_stage(&bg_app, &bg_state, Stage::Expanded, false);
                                } else {
                                    apply_stage(&bg_app, &bg_state, Stage::Capsule, false);
                                }
                            }
                        }
                        Stage::Capsule => {
                            if over {
                                *bg_state.last_inside_at.lock().unwrap() = Some(Instant::now());
                                if bg_state.armed_for_expand.load(Ordering::Relaxed)
                                    || is_left_button_down()
                                {
                                    bg_state.armed_for_expand.store(false, Ordering::Relaxed);
                                    apply_stage(&bg_app, &bg_state, Stage::Expanded, false);
                                }
                            } else {
                                let away_for = bg_state
                                    .last_inside_at
                                    .lock()
                                    .unwrap()
                                    .map(|t| t.elapsed())
                                    .unwrap_or_else(|| Duration::from_secs(10));
                                if away_for > Duration::from_millis(220) {
                                    bg_state.armed_for_expand.store(true, Ordering::Relaxed);
                                }
                                let shown_for = bg_state
                                    .capsule_revealed_at
                                    .lock()
                                    .unwrap()
                                    .map(|t| t.elapsed())
                                    .unwrap_or_default();
                                if shown_for >= Duration::from_secs(cfg.capsule_stay_secs) {
                                    apply_stage(&bg_app, &bg_state, Stage::Peek, false);
                                }
                            }
                        }
                        Stage::Expanded => {
                            if over || bg_state.pinned.load(Ordering::Relaxed) {
                                *bg_state.last_inside_at.lock().unwrap() = Some(Instant::now());
                            } else {
                                let away_for = bg_state
                                    .last_inside_at
                                    .lock()
                                    .unwrap()
                                    .map(|t| t.elapsed())
                                    .unwrap_or_else(|| Duration::from_secs(10));
                                if away_for > Duration::from_millis(320) {
                                    bg_state.armed_for_expand.store(false, Ordering::Relaxed);
                                    apply_stage(&bg_app, &bg_state, Stage::Capsule, false);
                                }
                            }
                        }
                        Stage::Settings => {
                            let lmb = is_left_button_down();
                            if !was_in_settings {
                                was_in_settings = true;
                                settings_prev_lmb = lmb;
                            } else if lmb && !settings_prev_lmb && !over && !bg_state.pinned.load(Ordering::Relaxed) {
                                // Click outside Settings dismisses immediately without saving draft changes
                                was_in_settings = false;
                                settings_prev_lmb = true;
                                bg_state.armed_for_expand.store(false, Ordering::Relaxed);
                                apply_stage(&bg_app, &bg_state, Stage::Peek, false);
                            } else {
                                settings_prev_lmb = lmb;
                            }
                        }
                    }
                    if curr != Stage::Settings {
                        was_in_settings = false;
                        settings_prev_lmb = true;
                    }

                    // Relax cursor polling slightly when tucked in Peek and cursor is far below top edge
                    let sleep_ms = if curr == Stage::Peek {
                        match cursor_pos {
                            Some((_, py)) if py > mon.y + 120 => 110,
                            _ => 55,
                        }
                    } else {
                        55
                    };
                    std::thread::sleep(Duration::from_millis(sleep_ms));
                }
            });

            // Dedicated SMTC media + Windows taskbar color watcher (zero-copy steady-state ticks)
            let media_app = handle.clone();
            let media_state = Arc::clone(&state_for_setup);
            std::thread::spawn(move || {
                let mut last_tb = get_taskbar_color();
                let mut last_emitted_thumb_key = String::new();
                let mut was_suspended = false;
                let mut loop_tick: u32 = 0;
                loop {
                    loop_tick = loop_tick.wrapping_add(1);
                    let hard_suspended = media_state.bar_hidden_by_user.load(Ordering::Relaxed)
                        || media_state.fullscreen_hidden.load(Ordering::Relaxed);
                    if hard_suspended {
                        was_suspended = true;
                        std::thread::sleep(Duration::from_millis(1000));
                        continue;
                    }
                    let is_peek_sleeping = media_state.peek_suspended.load(Ordering::Relaxed);
                    let force_sync = was_suspended;
                    was_suspended = false;

                    if !is_peek_sleeping && (force_sync || loop_tick % 15 == 0) {
                        let tb = get_taskbar_color();
                        if tb != last_tb || force_sync {
                            last_tb = tb.clone();
                            let _ = media_app.emit("taskbar:color", &tb);
                        }
                    }

                    let show = media_state.config.lock().unwrap().show_media;
                    let curr_stage = *media_state.stage.lock().unwrap();
                    let media_active_now = media_state.media.lock().unwrap().active;
                    if show {
                        if force_sync {
                            last_emitted_thumb_key.clear();
                        }
                        let (info, thumb_changed) =
                            get_media_info_with_thumb_key(&mut last_emitted_thumb_key);
                        // Wake WebView2 automatically if music starts while tucked in idle-sleep Peek
                        if info.active && is_peek_sleeping {
                            media_state.peek_suspended.store(false, Ordering::Relaxed);
                            if media_state.webview_suspended.swap(false, Ordering::Relaxed) {
                                if let Some(bar) = media_app.get_webview_window("bar") {
                                    set_webview_suspended(&bar, false);
                                }
                            }
                        }
                        let changed = {
                            let mut prev = media_state.media.lock().unwrap();
                            let same_track = prev.active == info.active
                                && prev.title == info.title
                                && prev.artist == info.artist
                                && prev.app == info.app
                                && prev.duration_ms == info.duration_ms;
                            let diff = force_sync
                                || thumb_changed
                                || !same_track
                                || prev.playing != info.playing
                                || prev.position_ms / 1000 != info.position_ms / 1000;
                            // Preserve cached thumbnail in `state.media` for synchronous `get_media` calls
                            // without re-cloning on every unchanged tick.
                            if thumb_changed || !info.active {
                                prev.thumbnail = info.thumbnail.clone();
                            }
                            prev.active = info.active;
                            prev.playing = info.playing;
                            prev.title = info.title.clone();
                            prev.artist = info.artist.clone();
                            prev.app = info.app.clone();
                            prev.position_ms = info.position_ms;
                            prev.duration_ms = info.duration_ms;
                            diff
                        };
                        if changed && (!is_peek_sleeping || info.active) {
                            let _ = media_app.emit("media:updated", &info);
                        }
                    } else {
                        last_emitted_thumb_key.clear();
                        let mut prev = media_state.media.lock().unwrap();
                        if prev.active {
                            *prev = MediaInfo::default();
                            if !is_peek_sleeping {
                                let _ = media_app.emit("media:updated", &*prev);
                            }
                        }
                    }
                    // Poll calmly when tucked in Peek; 1s when active/visible
                    let sleep_ms = if curr_stage == Stage::Peek {
                        if media_active_now {
                            2000
                        } else {
                            3000
                        }
                    } else {
                        1000
                    };
                    std::thread::sleep(Duration::from_millis(sleep_ms));
                }
            });

            // Real-time 4-band audio meter (runs WASAPI loopback ONLY while visible & playing)
            let audio_app = handle.clone();
            let audio_state = Arc::clone(&state_for_setup);
            std::thread::spawn(move || {
                let mut last_sent = [0.0_f32; 4];
                let mut was_active = false;
                loop {
                    let hidden = audio_state.bar_hidden_by_user.load(Ordering::Relaxed)
                        || audio_state.fullscreen_hidden.load(Ordering::Relaxed)
                        || audio_state.peek_suspended.load(Ordering::Relaxed);
                    let show_media = audio_state.config.lock().unwrap().show_media;
                    let stage_visible = *audio_state.stage.lock().unwrap() != Stage::Peek;
                    let playing = {
                        let m = audio_state.media.lock().unwrap();
                        m.active && m.playing
                    };

                    if hidden || !show_media || !stage_visible || !playing {
                        stop_audio_meter();
                        if was_active {
                            was_active = false;
                            last_sent = [0.0; 4];
                            let _ = audio_app.emit("audio:levels", last_sent);
                        }
                        std::thread::sleep(Duration::from_millis(180));
                        continue;
                    }

                    match sample_audio_levels() {
                        Some(levels) => {
                            let diff = (0..4).any(|i| (levels[i] - last_sent[i]).abs() >= 0.015);
                            let settling_to_zero =
                                (0..4).all(|i| levels[i] == 0.0) && (0..4).any(|i| last_sent[i] != 0.0);
                            if !was_active || diff || settling_to_zero {
                                last_sent = levels;
                                was_active = true;
                                let _ = audio_app.emit("audio:levels", levels);
                            }
                            std::thread::sleep(Duration::from_millis(33));
                        }
                        None => {
                            // Platform has no native audio meter (Linux/macOS fallback to CSS animation)
                            std::thread::sleep(Duration::from_millis(500));
                        }
                    }
                }
            });

            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running Pyra");
}

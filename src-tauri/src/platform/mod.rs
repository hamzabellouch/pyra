//! Platform abstraction layer.
//!
//! Each operating system lives in its own isolated folder (`windows/`, `macos/`, `linux/`)
//! exposing the exact same public API so developers can evolve any platform independently
//! without affecting the shared core (`lib.rs`, `config.rs`) or the UI (`ui/`).

pub mod common;

#[cfg(target_os = "windows")]
mod windows;
#[cfg(target_os = "windows")]
pub use self::windows::*;

#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
pub use self::macos::*;

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
pub use self::linux::*;

pub use common::{
    app_data_dir, build_shelf_item, cache_dir, cache_url_prefix, gc_image_cache,
    is_valid_cache_filename, load_shelf, migrate_data_url_to_cache, same_path, save_shelf,
    MediaInfo, MonitorRect, ShelfItem, TaskbarColor,
};

use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct QuickLink {
    pub name: String,
    #[serde(alias = "url")]
    pub target: String,
    /// Optional command-line arguments (critical for Chrome/Edge PWA `.lnk` shortcuts!)
    #[serde(default)]
    pub args: String,
    /// Optional working directory for `.lnk` shortcuts
    #[serde(default)]
    pub working_dir: String,
    /// "url" | "app" | "folder"
    #[serde(default = "default_kind")]
    pub kind: String,
    #[serde(default)]
    pub icon: String,
    /// Real Windows desktop icon extracted from dropped `.lnk` / `.exe` (base64 BMP data URL)
    #[serde(default)]
    pub icon_data: Option<String>,
    #[serde(default)]
    pub color: String,
}

fn default_kind() -> String {
    "url".into()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    pub language: String,           // "en" | "fr" | "ar"
    pub theme: String,              // "dark" | "light"
    pub match_taskbar_color: bool,  // Match Windows taskbar RGB color (default OFF)
    pub hover_glow: bool,           // Mouse hover radial sheen/glow on shell (default OFF)
    pub autostart_initialized: bool, // Tracks one-time default autostart enablement
    pub capsule_width: i32,         // 140..=340 logical px
    pub capsule_height: i32,        // 28..=44 logical px
    pub peek_visible_ratio: f32,    // 0.25..=0.50 (default 0.34 = first third)
    pub capsule_stay_secs: u64,     // seconds capsule stays visible (default 30)
    pub top_offset: i32,            // 0..=20 logical px when shown/expanded
    pub expanded_width: i32,        // wide rectangle width (default 580)
    pub expanded_height: i32,       // low-height rectangle (default 142)
    pub opacity: f32,               // 0.55..=0.98
    pub show_media: bool,           // Live Now Playing (Windows SMTC)
    pub auto_hide_fullscreen: bool, // Hide on fullscreen video/games
    pub monitor_index: usize,
    pub quick_links: Vec<QuickLink>,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            language: "en".into(),
            theme: "dark".into(),
            match_taskbar_color: false,
            hover_glow: false,
            autostart_initialized: false,
            capsule_width: 210,
            capsule_height: 34,
            peek_visible_ratio: 0.34,
            capsule_stay_secs: 30,
            top_offset: 6,
            expanded_width: 580,
            expanded_height: 142,
            opacity: 0.90,
            show_media: true,
            auto_hide_fullscreen: true,
            monitor_index: 0,
            // No forced defaults: user chooses apps, folders, or websites from the "+" button
            quick_links: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct LayoutConfig {
    pub capsule_width: i32,
    pub capsule_height: i32,
    pub peek_visible_ratio: f32,
    pub capsule_stay_secs: u64,
    pub top_offset: i32,
    pub expanded_width: i32,
    pub expanded_height: i32,
    pub show_media: bool,
    pub auto_hide_fullscreen: bool,
    pub monitor_index: usize,
}

impl AppConfig {
    pub fn layout(&self) -> LayoutConfig {
        LayoutConfig {
            capsule_width: self.capsule_width,
            capsule_height: self.capsule_height,
            peek_visible_ratio: self.peek_visible_ratio,
            capsule_stay_secs: self.capsule_stay_secs,
            top_offset: self.top_offset,
            expanded_width: self.expanded_width,
            expanded_height: self.expanded_height,
            show_media: self.show_media,
            auto_hide_fullscreen: self.auto_hide_fullscreen,
            monitor_index: self.monitor_index,
        }
    }

    pub fn config_path() -> PathBuf {
        crate::platform::app_data_dir().join("config.json")
    }

    pub fn load() -> Self {
        let path = Self::config_path();
        if let Ok(content) = fs::read_to_string(&path) {
            if let Ok(mut cfg) = serde_json::from_str::<AppConfig>(&content) {
                cfg.sanitize();
                return cfg;
            }
        }
        let default = Self::default();
        let _ = default.save();
        default
    }

    pub fn save(&self) -> Result<(), String> {
        let path = Self::config_path();
        let json = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        crate::platform::common::write_file_atomic(&path, &json)
    }

    pub fn sanitize(&mut self) {
        if self.language != "ar" && self.language != "en" && self.language != "fr" {
            self.language = "en".into();
        }
        if self.theme != "dark" && self.theme != "light" {
            self.theme = "dark".into();
        }
        self.capsule_width = self.capsule_width.clamp(140, 340);
        self.capsule_height = self.capsule_height.clamp(28, 44);
        self.peek_visible_ratio = self.peek_visible_ratio.clamp(0.25, 0.5);
        self.capsule_stay_secs = self.capsule_stay_secs.clamp(5, 300);
        self.top_offset = self.top_offset.clamp(0, 20);
        self.expanded_width = self.expanded_width.clamp(420, 920);
        self.expanded_height = self.expanded_height.clamp(112, 220);
        self.opacity = self.opacity.clamp(0.55, 0.98);
    }
}

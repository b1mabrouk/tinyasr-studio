use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;

const APP_FOLDER_NAME: &str = "TinyASR-Studio";

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct SubtitleStyle {
    pub font_family: String,
    pub custom_font_path: String,
    pub font_size: u32,
    pub bold: bool,
    pub primary_color: String,
    pub secondary_color: String,
    pub outline_color: String,
    pub outline_width: f32,
    pub bg_opacity: f32,
    pub margin_bottom: u32,
    pub alignment: String, // "bottom" | "middle" | "top"
}

impl Default for SubtitleStyle {
    fn default() -> Self {
        #[cfg(target_os = "windows")]
        let default_font = "Segoe UI";
        #[cfg(not(target_os = "windows"))]
        let default_font = "Arial";
        Self {
            font_family: default_font.to_string(),
            custom_font_path: String::new(),
            font_size: 24,
            bold: true,
            primary_color: "#FFFFFF".to_string(),
            secondary_color: "#FDE68A".to_string(),
            outline_color: "#000000".to_string(),
            outline_width: 2.2,
            bg_opacity: 0.62,
            margin_bottom: 48,
            alignment: "bottom".to_string(),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    pub ui_lang: String,
    pub asr_lang: String,
    pub beam: usize,
    pub threads: usize,
    pub smart_merge: bool,
    pub hotwords: String,
    pub translate_lang: String,
    pub auto_translate: bool,
    pub download_video: bool,
    pub translate_engine: String,
    pub ai_provider: String,
    pub ai_base_url: String,
    pub ai_model: String,
    pub ai_api_key: String,
    pub ai_context: String,
    pub last_project_id: String,
    pub sub_style: SubtitleStyle,
}

impl Default for AppConfig {
    fn default() -> Self {
        let default_threads = std::thread::available_parallelism()
            .map(|n| n.get().min(8))
            .unwrap_or(4);
        Self {
            ui_lang: "en".to_string(),
            asr_lang: "auto".to_string(),
            beam: 4,
            threads: default_threads,
            smart_merge: true,
            hotwords: String::new(),
            translate_lang: "ar".to_string(),
            auto_translate: false,
            download_video: true,
            translate_engine: "google".to_string(),
            ai_provider: "gemini".to_string(),
            ai_base_url: "https://generativelanguage.googleapis.com/v1beta/openai".to_string(),
            ai_model: "gemini-2.5-flash".to_string(),
            ai_api_key: String::new(),
            ai_context: String::new(),
            last_project_id: String::new(),
            sub_style: SubtitleStyle::default(),
        }
    }
}

fn portable_base_dir() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let dir = exe.parent()?.to_path_buf();
    if dir.join("portable.txt").is_file() || dir.join("models").is_dir() {
        Some(dir)
    } else {
        None
    }
}

pub fn models_dir() -> PathBuf {
    if let Some(base) = portable_base_dir() {
        let p = base.join("models");
        let _ = fs::create_dir_all(&p);
        return p;
    }
    let base = dirs::data_local_dir()
        .or_else(dirs::home_dir)
        .unwrap_or_else(|| PathBuf::from("."));
    let p = base.join(APP_FOLDER_NAME).join("models");
    let _ = fs::create_dir_all(&p);
    p
}

pub fn translate_models_dir() -> PathBuf {
    if let Some(base) = portable_base_dir() {
        let p = base.join("translate_models");
        let _ = fs::create_dir_all(&p);
        return p;
    }
    let base = dirs::data_local_dir()
        .or_else(dirs::home_dir)
        .unwrap_or_else(|| PathBuf::from("."));
    let p = base.join(APP_FOLDER_NAME).join("translate_models");
    let _ = fs::create_dir_all(&p);
    p
}

pub fn projects_dir() -> PathBuf {
    if let Some(base) = portable_base_dir() {
        let p = base.join("projects");
        let _ = fs::create_dir_all(&p);
        return p;
    }
    let base = dirs::data_local_dir()
        .or_else(dirs::home_dir)
        .unwrap_or_else(|| PathBuf::from("."));
    let p = base.join(APP_FOLDER_NAME).join("projects");
    let _ = fs::create_dir_all(&p);
    p
}

pub fn fonts_dir() -> PathBuf {
    if let Some(base) = portable_base_dir() {
        let p = base.join("fonts");
        let _ = fs::create_dir_all(&p);
        return p;
    }
    let base = dirs::data_local_dir()
        .or_else(dirs::home_dir)
        .unwrap_or_else(|| PathBuf::from("."));
    let p = base.join(APP_FOLDER_NAME).join("fonts");
    let _ = fs::create_dir_all(&p);
    p
}

/// Always returns a user-writable directory for WebView2 user data (avoids crashes in Program Files).
pub fn webview_data_dir() -> PathBuf {
    let base = dirs::data_local_dir()
        .or_else(dirs::home_dir)
        .unwrap_or_else(std::env::temp_dir);
    let p = base.join(APP_FOLDER_NAME).join("WebView2");
    let _ = fs::create_dir_all(&p);
    p
}

pub fn startup_log_path() -> PathBuf {
    let base = dirs::data_local_dir()
        .or_else(dirs::home_dir)
        .unwrap_or_else(std::env::temp_dir);
    let dir = base.join(APP_FOLDER_NAME);
    let _ = fs::create_dir_all(&dir);
    dir.join("startup-error.log")
}

pub fn config_path() -> PathBuf {
    if let Some(base) = portable_base_dir() {
        return base.join("config.json");
    }
    let base = dirs::config_dir()
        .or_else(dirs::data_local_dir)
        .or_else(dirs::home_dir)
        .unwrap_or_else(|| PathBuf::from("."));
    base.join(APP_FOLDER_NAME).join("config.json")
}

pub fn load_config() -> AppConfig {
    let path = config_path();
    let Ok(raw) = fs::read_to_string(&path) else {
        return AppConfig::default();
    };
    serde_json::from_str::<AppConfig>(&raw).unwrap_or_default()
}

pub fn save_config(cfg: &AppConfig) -> Result<(), String> {
    let path = config_path();
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("Failed to create config dir: {e}"))?;
    }
    let json =
        serde_json::to_string_pretty(cfg).map_err(|e| format!("Failed to serialize config: {e}"))?;
    fs::write(&path, json).map_err(|e| format!("Failed to write config: {e}"))
}

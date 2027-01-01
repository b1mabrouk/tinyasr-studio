#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod burn;
mod config;
mod media;
mod models;
mod projects;
mod server;
mod transcribe;
mod translate;
mod updater;

use burn::{burn_subtitles_to_video, import_custom_font, list_available_fonts, BurnOptions, FontOption};
use config::{
    load_config, models_dir, save_config, startup_log_path, translate_models_dir, webview_data_dir,
    AppConfig, SubtitleStyle,
};
use media::{find_executable, open_in_file_manager, open_with_default_app, sanitize_filename};
use models::{language_catalog_status, total_cached_bytes, LangStatus};
use projects::{
    copy_temp_media_to_project, delete_project, list_projects, load_project, new_project_id,
    rename_project, save_project, ProjectData, ProjectSummary,
};
use serde::{Deserialize, Serialize};
use server::{is_audio_only, MediaServer};
use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use tao::dpi::LogicalSize;
use tao::event::{Event, StartCause, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoopBuilder};
use tao::window::{Fullscreen, Icon, WindowBuilder};
use transcribe::{
    format_srt_mode, format_txt_mode, format_vtt_mode, is_subtitle_file, load_subtitle_file,
    run_transcription, write_utf8_bom, Cue, ExportMode, TranscribeOutput, TranscribeParams,
    TranscribeStats, WorkerEvent,
};
use translate::{translate_catalog, translate_cues, TranslateLangItem, TranslateOptions};
use updater::{UpdateInfo, CURRENT_VERSION};
use wry::{DragDropEvent, WebContext, WebViewBuilder};

const ICON_RGBA: &[u8] = include_bytes!("../assets/icon_64.rgba");

#[derive(Debug, Deserialize)]
#[serde(tag = "cmd")]
enum IpcCmd {
    #[serde(rename = "init")]
    Init,
    #[serde(rename = "save_config")]
    SaveConfig {
        ui_lang: String,
        asr_lang: String,
        beam: usize,
        threads: usize,
        smart_merge: bool,
        hotwords: String,
        translate_lang: String,
        auto_translate: bool,
        download_video: bool,
        #[serde(default)]
        translate_engine: String,
        #[serde(default)]
        ai_provider: String,
        #[serde(default)]
        ai_base_url: String,
        #[serde(default)]
        ai_model: String,
        #[serde(default)]
        ai_api_key: String,
        #[serde(default)]
        ai_context: String,
    },
    #[serde(rename = "pick_file")]
    PickFile,
    #[serde(rename = "pick_subtitle")]
    PickSubtitle,
    #[serde(rename = "load_subtitle")]
    LoadSubtitle { path: String },
    #[serde(rename = "load_media")]
    LoadMedia { path: String },
    #[serde(rename = "start")]
    Start {
        mode: String,
        input: String,
        lang: String,
        beam: usize,
        threads: usize,
        smart_merge: bool,
        hotwords: String,
        translate_lang: String,
        auto_translate: bool,
        download_video: bool,
        #[serde(default)]
        translate_engine: String,
        #[serde(default)]
        ai_provider: String,
        #[serde(default)]
        ai_base_url: String,
        #[serde(default)]
        ai_model: String,
        #[serde(default)]
        ai_api_key: String,
        #[serde(default)]
        ai_context: String,
    },
    #[serde(rename = "translate")]
    Translate {
        target_lang: String,
        #[serde(default)]
        source_lang: Option<String>,
        #[serde(default)]
        translate_engine: String,
        #[serde(default)]
        ai_provider: String,
        #[serde(default)]
        ai_base_url: String,
        #[serde(default)]
        ai_model: String,
        #[serde(default)]
        ai_api_key: String,
        #[serde(default)]
        ai_context: String,
    },
    #[serde(rename = "update_cue")]
    UpdateCue {
        id: usize,
        text: Option<String>,
        translation: Option<String>,
    },
    #[serde(rename = "set_fullscreen")]
    SetFullscreen { enabled: bool },
    #[serde(rename = "cancel")]
    Cancel,
    #[serde(rename = "save_file")]
    SaveFile {
        format: String,
        variant: Option<String>,
    },
    #[serde(rename = "open_subtitle_edit")]
    OpenSubtitleEdit { variant: Option<String> },
    #[serde(rename = "open_models_dir")]
    OpenModelsDir,
    #[serde(rename = "check_update")]
    CheckUpdate {
        #[serde(default)]
        manual: bool,
    },
    #[serde(rename = "start_update")]
    StartUpdate,
    #[serde(rename = "cancel_update")]
    CancelUpdate,
    #[serde(rename = "open_release_page")]
    OpenReleasePage { url: String },
    #[serde(rename = "new_project")]
    NewProject,
    #[serde(rename = "open_project")]
    OpenProject { id: String },
    #[serde(rename = "delete_project")]
    DeleteProject { id: String },
    #[serde(rename = "rename_project")]
    RenameProject { id: String, name: String },
    #[serde(rename = "update_sub_style")]
    UpdateSubStyle { style: SubtitleStyle },
    #[serde(rename = "import_font")]
    ImportFont,
    #[serde(rename = "burn_video")]
    BurnVideo {
        variant: String,
        style: SubtitleStyle,
        crf: u8,
        preset: String,
    },
    #[serde(rename = "cancel_burn")]
    CancelBurn,
    #[serde(rename = "open_path_folder")]
    OpenPathFolder { path: String },
}

#[derive(Clone, Debug, Serialize)]
#[serde(tag = "type")]
enum AppEvent {
    #[serde(rename = "init")]
    Init {
        app_version: String,
        languages: Vec<LangStatus>,
        translate_languages: Vec<TranslateLangItem>,
        cached_bytes: u64,
        cpu_threads: usize,
        has_ffmpeg: bool,
        has_ytdlp: bool,
        has_subtitle_edit: bool,
        config: AppConfig,
        projects: Vec<ProjectSummary>,
        fonts: Vec<FontOption>,
        active_project: Option<ProjectData>,
        active_media_url: Option<String>,
        active_is_audio: bool,
    },
    #[serde(rename = "projects_updated")]
    ProjectsUpdated {
        projects: Vec<ProjectSummary>,
        active_id: Option<String>,
    },
    #[serde(rename = "project_loaded")]
    ProjectLoaded {
        project: ProjectData,
        media_url: Option<String>,
        is_audio: bool,
    },
    #[serde(rename = "project_cleared")]
    ProjectCleared,
    #[serde(rename = "fonts_updated")]
    FontsUpdated {
        fonts: Vec<FontOption>,
        selected_family: Option<String>,
    },
    #[serde(rename = "burn_progress")]
    BurnProgress { percent: f32, message: String },
    #[serde(rename = "burn_done")]
    BurnDone { path: String },
    #[serde(rename = "burn_error")]
    BurnError { message: String },
    #[serde(rename = "file_selected")]
    FileSelected { path: String },
    #[serde(rename = "subtitle_loaded")]
    SubtitleLoaded {
        stats: TranscribeStats,
        cues: Vec<Cue>,
        filename: String,
    },
    #[serde(rename = "media_ready")]
    MediaReady {
        url: String,
        is_audio: bool,
        title: String,
    },
    #[serde(rename = "drag_hover")]
    DragHover { active: bool },
    #[serde(rename = "progress")]
    Progress {
        stage: String,
        message: String,
        percent: f32,
    },
    #[serde(rename = "lang_detected")]
    LangDetected { lang: String, prob: f32 },
    #[serde(rename = "cues")]
    Cues {
        new_cues: Vec<Cue>,
        words_count: usize,
        cues_count: usize,
        elapsed_s: f64,
        audio_pos_s: f64,
        audio_duration_s: f64,
    },
    #[serde(rename = "done")]
    Done {
        stats: TranscribeStats,
        cues: Vec<Cue>,
        languages: Vec<LangStatus>,
        cached_bytes: u64,
    },
    #[serde(rename = "translate_progress")]
    TranslateProgress {
        message: String,
        percent: f32,
        updates: Vec<(usize, String)>,
    },
    #[serde(rename = "translate_done")]
    TranslateDone {
        target_lang: String,
        route: String,
        count: usize,
    },
    #[serde(rename = "translate_error")]
    TranslateError { message: String },
    #[serde(rename = "fullscreen")]
    Fullscreen { enabled: bool },
    #[serde(rename = "error")]
    Error { message: String },
    #[serde(rename = "toast")]
    Toast { message: String },
    #[serde(rename = "update_available")]
    UpdateAvailable { info: UpdateInfo },
    #[serde(rename = "update_up_to_date")]
    UpdateUpToDate { version: String, manual: bool },
    #[serde(rename = "update_progress")]
    UpdateProgress {
        percent: f32,
        downloaded_bytes: u64,
        total_bytes: u64,
    },
    #[serde(rename = "update_error")]
    UpdateError { message: String, manual: bool },
    #[serde(rename = "exit_for_update")]
    ExitForUpdate,
}

fn eval_event(webview: &wry::WebView, ev: &AppEvent) {
    if let Ok(json) = serde_json::to_string(ev) {
        let safe = json
            .replace('\u{2028}', "\\u2028")
            .replace('\u{2029}', "\\u2029");
        let script = format!("window.__onRustEvent && window.__onRustEvent({safe});");
        let _ = webview.evaluate_script(&script);
    }
}

fn persist_active_project(
    active_proj: &Arc<Mutex<Option<ProjectData>>>,
    proxy: &tao::event_loop::EventLoopProxy<AppEvent>,
) {
    let saved_id = {
        let Ok(mut g) = active_proj.lock() else {
            return;
        };
        let Some(ref mut proj) = *g else {
            return;
        };
        match save_project(proj) {
            Ok(summary) => Some(summary.id),
            Err(_) => None,
        }
    };
    if let Some(id) = saved_id {
        let mut cfg = load_config();
        if cfg.last_project_id != id {
            cfg.last_project_id = id.clone();
            let _ = save_config(&cfg);
        }
        let _ = proxy.send_event(AppEvent::ProjectsUpdated {
            projects: list_projects(),
            active_id: Some(id),
        });
    }
}

fn handle_subtitle_import(
    path: PathBuf,
    output_arc: &Arc<Mutex<Option<TranscribeOutput>>>,
    active_proj: &Arc<Mutex<Option<ProjectData>>>,
    proxy: &tao::event_loop::EventLoopProxy<AppEvent>,
) {
    match load_subtitle_file(&path) {
        Ok(mut out) => {
            if let Ok(mut guard) = output_arc.lock() {
                if let Some(ref prev) = *guard {
                    if prev.stats.media_path.is_some() {
                        out.stats.media_path = prev.stats.media_path.clone();
                    }
                }
                *guard = Some(out.clone());
            }
            let filename = path
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("subtitle")
                .to_string();
            let cfg = load_config();
            if let Ok(mut pg) = active_proj.lock() {
                let mut proj = pg.take().unwrap_or_else(|| ProjectData {
                    id: new_project_id(),
                    name: out.stats.title.clone(),
                    input_mode: "file".to_string(),
                    translate_lang: cfg.translate_lang.clone(),
                    sub_style: cfg.sub_style.clone(),
                    ..Default::default()
                });
                if proj.name.trim().is_empty() {
                    proj.name = out.stats.title.clone();
                }
                if proj.media_path.is_none() {
                    proj.media_path = out.stats.media_path.clone();
                }
                proj.stats = Some(out.stats.clone());
                proj.cues = out.cues.clone();
                *pg = Some(proj);
            }
            persist_active_project(active_proj, proxy);
            let _ = proxy.send_event(AppEvent::SubtitleLoaded {
                stats: out.stats,
                cues: out.cues,
                filename,
            });
        }
        Err(message) => {
            let _ = proxy.send_event(AppEvent::Error { message });
        }
    }
}

fn spawn_translation_job(
    opts: TranslateOptions,
    source_lang_override: Option<String>,
    cancel: Arc<AtomicBool>,
    output_arc: Arc<Mutex<Option<TranscribeOutput>>>,
    active_proj: Arc<Mutex<Option<ProjectData>>>,
    proxy: tao::event_loop::EventLoopProxy<AppEvent>,
) {
    thread::spawn(move || {
        let snapshot = output_arc
            .lock()
            .ok()
            .and_then(|g| g.as_ref().map(|o| (o.cues.clone(), o.stats.detected_lang.clone())));
        let Some((cues, detected_lang)) = snapshot else {
            let _ = proxy.send_event(AppEvent::TranslateError {
                message: "No transcript available to translate.".to_string(),
            });
            return;
        };
        let src_lang = source_lang_override
            .filter(|s| {
                let t = s.trim();
                !t.is_empty() && !t.eq_ignore_ascii_case("auto")
            })
            .unwrap_or(detected_lang);
        if cues.is_empty() {
            let _ = proxy.send_event(AppEvent::TranslateError {
                message: "Transcript is empty.".to_string(),
            });
            return;
        }
        let cache_dir = translate_models_dir();
        let p_ev = proxy.clone();
        let res = translate_cues(&cues, &src_lang, &opts, &cache_dir, &cancel, |pct, msg, updates| {
            let _ = p_ev.send_event(AppEvent::TranslateProgress {
                message: msg.to_string(),
                percent: pct,
                updates,
            });
        });
        match res {
            Ok((translated, route)) => {
                let count = translated.len();
                let mut updated_cues: Option<Vec<Cue>> = None;
                if let Ok(mut guard) = output_arc.lock() {
                    if let Some(ref mut out) = *guard {
                        for (c, tr_text) in out.cues.iter_mut().zip(translated.into_iter()) {
                            c.translation = Some(tr_text);
                        }
                        updated_cues = Some(out.cues.clone());
                    }
                }
                if let Some(ref cs) = updated_cues {
                    if let Ok(mut pg) = active_proj.lock() {
                        if let Some(ref mut proj) = *pg {
                            proj.cues = cs.clone();
                            proj.translate_lang = opts.target_lang.clone();
                            proj.tr_status = format!("{count} ({route})");
                        }
                    }
                    persist_active_project(&active_proj, &proxy);
                }
                let _ = proxy.send_event(AppEvent::TranslateDone {
                    target_lang: opts.target_lang,
                    route,
                    count,
                });
            }
            Err(message) => {
                let _ = proxy.send_event(AppEvent::TranslateError { message });
            }
        }
    });
}

fn run_cli(args: &[String]) -> Result<(), String> {
    let mut input: Option<String> = None;
    let mut lang = String::from("auto");
    let mut translate_to: Option<String> = None;
    let mut translate_engine = String::from("google");
    let mut ai_provider = String::from("gemini");
    let mut ai_base_url = String::new();
    let mut ai_model = String::new();
    let mut ai_api_key = std::env::var("TINYASR_AI_KEY").unwrap_or_default();
    let mut ai_context = String::new();
    let mut variant = ExportMode::Original;
    let mut out_path: Option<PathBuf> = None;
    let mut stats_out: Option<PathBuf> = None;
    let mut custom_models_dir: Option<PathBuf> = None;
    let mut custom_tr_dir: Option<PathBuf> = None;
    let mut hotwords = String::new();
    let mut beam = tinyasr::DEFAULT_BEAM;
    let mut smart_merge = true;
    let mut keep_video = false;
    let mut burn_out: Option<PathBuf> = None;
    let mut burn_sub: Option<PathBuf> = None;
    let mut burn_font: Option<String> = None;
    let mut threads = thread::available_parallelism()
        .map(|n| n.get().min(8))
        .unwrap_or(4);

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--lang" | "-l" => {
                i += 1;
                if let Some(v) = args.get(i) {
                    lang = v.clone();
                }
            }
            "--translate" | "-T" => {
                i += 1;
                if let Some(v) = args.get(i) {
                    translate_to = Some(v.clone());
                }
            }
            "--translate-engine" => {
                i += 1;
                if let Some(v) = args.get(i) {
                    translate_engine = v.clone();
                }
            }
            "--ai-provider" => {
                i += 1;
                if let Some(v) = args.get(i) {
                    ai_provider = v.clone();
                }
            }
            "--ai-base-url" => {
                i += 1;
                if let Some(v) = args.get(i) {
                    ai_base_url = v.clone();
                }
            }
            "--ai-model" => {
                i += 1;
                if let Some(v) = args.get(i) {
                    ai_model = v.clone();
                }
            }
            "--ai-key" => {
                i += 1;
                if let Some(v) = args.get(i) {
                    ai_api_key = v.clone();
                }
            }
            "--ai-context" => {
                i += 1;
                if let Some(v) = args.get(i) {
                    ai_context = v.clone();
                }
            }
            "--variant" => {
                i += 1;
                if let Some(v) = args.get(i) {
                    variant = ExportMode::from_str_lossy(v);
                }
            }
            "--out" | "-o" => {
                i += 1;
                if let Some(v) = args.get(i) {
                    out_path = Some(PathBuf::from(v));
                }
            }
            "--stats-out" => {
                i += 1;
                if let Some(v) = args.get(i) {
                    stats_out = Some(PathBuf::from(v));
                }
            }
            "--models-dir" => {
                i += 1;
                if let Some(v) = args.get(i) {
                    custom_models_dir = Some(PathBuf::from(v));
                }
            }
            "--translate-models-dir" => {
                i += 1;
                if let Some(v) = args.get(i) {
                    custom_tr_dir = Some(PathBuf::from(v));
                }
            }
            "--threads" | "-t" => {
                i += 1;
                if let Some(v) = args.get(i).and_then(|s| s.parse().ok()) {
                    threads = v;
                }
            }
            "--beam" | "-b" => {
                i += 1;
                if let Some(v) = args.get(i).and_then(|s| s.parse().ok()) {
                    beam = v;
                }
            }
            "--hotwords" => {
                i += 1;
                if let Some(v) = args.get(i) {
                    hotwords = v.clone();
                }
            }
            "--no-merge" => {
                smart_merge = false;
            }
            "--keep-video" => {
                keep_video = true;
            }
            "--burn" => {
                i += 1;
                if let Some(v) = args.get(i) {
                    burn_out = Some(PathBuf::from(v));
                }
            }
            "--sub" => {
                i += 1;
                if let Some(v) = args.get(i) {
                    burn_sub = Some(PathBuf::from(v));
                }
            }
            "--font" => {
                i += 1;
                if let Some(v) = args.get(i) {
                    burn_font = Some(v.clone());
                }
            }
            s if !s.starts_with('-') && input.is_none() => {
                input = Some(s.to_string());
            }
            other => {
                return Err(format!("Unknown CLI argument: {other}"));
            }
        }
        i += 1;
    }

    let input = input.ok_or_else(|| {
        "Usage: tinyasr-studio --cli <file_or_url> --lang <auto|en|ar|tr|...> [--translate ar] [--variant original|translated|bilingual] [--burn <out.mp4> --sub <file.srt> --font <family>] --out <file.srt|vtt|txt|json>".to_string()
    })?;
    if let Some(bo) = burn_out {
        let cancel = AtomicBool::new(false);
        let sub_path = burn_sub
            .ok_or_else(|| "--burn requires --sub <file.srt|vtt>".to_string())?;
        let loaded = load_subtitle_file(&sub_path)?;
        let mut style = SubtitleStyle::default();
        if let Some(f) = burn_font {
            style.font_family = f;
        }
        let opts = BurnOptions {
            variant: match variant {
                ExportMode::Translated => "translated".to_string(),
                ExportMode::Bilingual => "bilingual".to_string(),
                ExportMode::Original => "original".to_string(),
            },
            style,
            crf: 21,
            preset: "fast".to_string(),
        };
        return burn_subtitles_to_video(
            std::path::Path::new(&input),
            &loaded.cues,
            &opts,
            &bo,
            &cancel,
            |_, _| {},
        );
    }
    let out = out_path.ok_or_else(|| "Missing required --out <path>".to_string())?;
    let mode = if input.starts_with("http://") || input.starts_with("https://") {
        "url".to_string()
    } else {
        "file".to_string()
    };
    let cancel = AtomicBool::new(false);
    let mut output = if mode == "file" && is_subtitle_file(std::path::Path::new(&input)) {
        let mut loaded = load_subtitle_file(std::path::Path::new(&input))?;
        if !lang.trim().is_empty() && !lang.trim().eq_ignore_ascii_case("auto") {
            loaded.stats.detected_lang = lang.trim().to_string();
        }
        loaded
    } else {
        let mdir = custom_models_dir.unwrap_or_else(models_dir);
        let params = TranscribeParams {
            mode,
            input,
            lang,
            beam,
            threads,
            hotwords,
            smart_merge,
            keep_video,
        };
        run_transcription(&params, &mdir, &cancel, |_| {})?
    };

    let mut route_used: Option<String> = None;
    if let Some(trg) = translate_to.as_deref() {
        let tr_dir = custom_tr_dir.unwrap_or_else(translate_models_dir);
        let opts = TranslateOptions {
            engine: translate_engine,
            target_lang: trg.to_string(),
            ai_provider,
            ai_base_url,
            ai_model,
            ai_api_key,
            ai_context,
        };
        let (translations, route) = translate_cues(
            &output.cues,
            &output.stats.detected_lang,
            &opts,
            &tr_dir,
            &cancel,
            |_, _, _| {},
        )?;
        route_used = Some(route);
        for (c, tr_text) in output.cues.iter_mut().zip(translations.into_iter()) {
            c.translation = Some(tr_text);
        }
        if variant == ExportMode::Original {
            variant = ExportMode::Translated;
        }
    }

    let ext = out
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("srt")
        .to_ascii_lowercase();
    match ext.as_str() {
        "vtt" => write_utf8_bom(&out, &format_vtt_mode(&output.cues, variant))?,
        "txt" => write_utf8_bom(&out, &format_txt_mode(&output.cues, variant))?,
        "json" => {
            let j = serde_json::to_string_pretty(&output).map_err(|e| e.to_string())?;
            fs::write(&out, j).map_err(|e| e.to_string())?;
        }
        _ => write_utf8_bom(&out, &format_srt_mode(&output.cues, variant))?,
    }
    if let Some(sp) = stats_out {
        let val = serde_json::json!({
            "stats": output.stats,
            "translate_to": translate_to,
            "route": route_used,
            "variant": format!("{variant:?}"),
        });
        fs::write(&sp, serde_json::to_string_pretty(&val).unwrap_or_default())
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() >= 2 {
        match args[1].as_str() {
            "--version" | "-V" => {
                println!("tinyasr-studio {}", env!("CARGO_PKG_VERSION"));
                return;
            }
            "--help" | "-h" => {
                println!(
                    "TinyASR Studio v{}\n\n\
                     GUI Mode:\n  tinyasr-studio\n\n\
                     CLI Mode:\n  tinyasr-studio --cli <file_or_url> --lang <auto|en|ar|tr|...> --out <file.srt|vtt|txt|json>\n\
                     Options:\n  --translate CODE          Target language code (e.g. ar, en, fr, es)\n  --translate-engine ENG    google (default) | ai | offline\n  --ai-provider PROV        gemini | openai | deepseek | groq | ollama | lmstudio | custom\n  --ai-base-url URL         OpenAI-compatible API base URL\n  --ai-model MODEL          Model name for AI translation\n  --ai-key KEY              API key (or set TINYASR_AI_KEY env var)\n  --ai-context TEXT         Context / glossary notes for AI translation\n  --variant MODE            original | translated | bilingual\n  --threads N               Worker threads (default: auto up to 8)\n  --beam 4|1                Beam width (4 = accuracy, 1 = fastest)\n  --hotwords STR            Comma-separated context hotwords\n  --no-merge                Disable Smart Subtitle Merge\n  --keep-video              Keep downloaded MP4 from URL\n  --models-dir P            Override ASR models directory\n  --translate-models-dir P  Override fxtranslate models directory\n  --stats-out P             Write stats JSON to path",
                    env!("CARGO_PKG_VERSION")
                );
                return;
            }
            "--cli" => {
                if let Err(e) = run_cli(&args[2..]) {
                    eprintln!("Error: {e}");
                    let _ = fs::write(
                        std::env::temp_dir().join("tinyasr_studio_cli_error.txt"),
                        &e,
                    );
                    std::process::exit(1);
                }
                return;
            }
            "--check-update" => {
                let mut assume_ver = CURRENT_VERSION.to_string();
                let mut stats_out: Option<PathBuf> = None;
                let mut j = 2;
                while j < args.len() {
                    match args[j].as_str() {
                        "--assume-version" => {
                            j += 1;
                            if let Some(v) = args.get(j) {
                                assume_ver = v.clone();
                            }
                        }
                        "--stats-out" => {
                            j += 1;
                            if let Some(v) = args.get(j) {
                                stats_out = Some(PathBuf::from(v));
                            }
                        }
                        _ => {}
                    }
                    j += 1;
                }
                match updater::check_for_update_report(&assume_ver) {
                    Ok(report) => {
                        let json =
                            serde_json::to_string_pretty(&report).unwrap_or_default();
                        println!("{json}");
                        if let Some(sp) = stats_out {
                            let _ = fs::write(sp, &json);
                        }
                    }
                    Err(e) => {
                        eprintln!("Update check error: {e}");
                        if let Some(sp) = stats_out {
                            let _ = fs::write(
                                sp,
                                serde_json::json!({ "error": e }).to_string(),
                            );
                        }
                        std::process::exit(1);
                    }
                }
                return;
            }
            _ => {}
        }
    }

    thread::spawn(|| updater::cleanup_old_updates());

    let media_server = Arc::new(MediaServer::start().expect("Failed to start local media server"));
    let event_loop = EventLoopBuilder::<AppEvent>::with_user_event().build();
    let proxy = event_loop.create_proxy();

    let app_icon = Icon::from_rgba(ICON_RGBA.to_vec(), 64, 64).ok();
    let window = WindowBuilder::new()
        .with_title("TinyASR Studio")
        .with_window_icon(app_icon)
        .with_inner_size(LogicalSize::new(1280.0, 820.0))
        .with_min_inner_size(LogicalSize::new(900.0, 650.0))
        .build(&event_loop)
        .expect("Failed to create window");

    let cancel_flag = Arc::new(AtomicBool::new(false));
    let burn_cancel = Arc::new(AtomicBool::new(false));
    let update_cancel = Arc::new(AtomicBool::new(false));
    let available_update: Arc<Mutex<Option<UpdateInfo>>> = Arc::new(Mutex::new(None));
    let last_output: Arc<Mutex<Option<TranscribeOutput>>> = Arc::new(Mutex::new(None));
    let active_project: Arc<Mutex<Option<ProjectData>>> = Arc::new(Mutex::new(None));

    let proxy_ipc = proxy.clone();
    let cancel_ipc = cancel_flag.clone();
    let burn_cancel_ipc = burn_cancel.clone();
    let upd_cancel_ipc = update_cancel.clone();
    let upd_info_ipc = available_update.clone();
    let output_ipc = last_output.clone();
    let proj_ipc = active_project.clone();
    let server_ipc = media_server.clone();
    let proxy_dd = proxy.clone();
    let server_dd = media_server.clone();
    let output_dd = last_output.clone();
    let proj_dd = active_project.clone();

    let mut web_context = WebContext::new(Some(webview_data_dir()));

    let webview_res = WebViewBuilder::new_with_web_context(&mut web_context)
        .with_html(include_str!("ui.html"))
        .with_ipc_handler(move |req| {
            let Ok(cmd) = serde_json::from_str::<IpcCmd>(req.body()) else {
                return;
            };
            match cmd {
                IpcCmd::Init => {
                    let mdir = models_dir();
                    let cfg = load_config();
                    let cpu_threads = thread::available_parallelism()
                        .map(|n| n.get())
                        .unwrap_or(4);
                    let projects = list_projects();
                    let fonts = list_available_fonts(&server_ipc);

                    // Auto-restore last active project (or newest saved project if last_project_id is still valid)
                    let mut restored_proj: Option<ProjectData> = None;
                    let mut restored_media_url: Option<String> = None;
                    let mut restored_is_audio = false;
                    let target_id = if !cfg.last_project_id.trim().is_empty() {
                        Some(cfg.last_project_id.clone())
                    } else {
                        None
                    };
                    if let Some(pid) = target_id {
                        if let Ok(proj) = load_project(&pid) {
                            if let Some(ref mp) = proj.media_path {
                                let pb = PathBuf::from(mp);
                                if pb.is_file() {
                                    restored_media_url = Some(server_ipc.set_media(pb.clone()));
                                    restored_is_audio = is_audio_only(&pb);
                                }
                            }
                            if let Ok(mut og) = output_ipc.lock() {
                                if let Some(ref st) = proj.stats {
                                    *og = Some(TranscribeOutput {
                                        stats: st.clone(),
                                        cues: proj.cues.clone(),
                                        words: Vec::new(),
                                    });
                                } else if !proj.cues.is_empty() {
                                    *og = Some(TranscribeOutput {
                                        stats: TranscribeStats {
                                            title: proj.name.clone(),
                                            media_path: proj.media_path.clone(),
                                            cues_count: proj.cues.len(),
                                            ..Default::default()
                                        },
                                        cues: proj.cues.clone(),
                                        words: Vec::new(),
                                    });
                                }
                            }
                            if let Ok(mut pg) = proj_ipc.lock() {
                                *pg = Some(proj.clone());
                            }
                            restored_proj = Some(proj);
                        }
                    }

                    let _ = proxy_ipc.send_event(AppEvent::Init {
                        app_version: CURRENT_VERSION.to_string(),
                        languages: language_catalog_status(&mdir),
                        translate_languages: translate_catalog(),
                        cached_bytes: total_cached_bytes(&mdir),
                        cpu_threads,
                        has_ffmpeg: find_executable("ffmpeg").is_some(),
                        has_ytdlp: find_executable("yt-dlp").is_some(),
                        has_subtitle_edit: find_executable("SubtitleEdit").is_some(),
                        config: cfg,
                        projects,
                        fonts,
                        active_project: restored_proj,
                        active_media_url: restored_media_url,
                        active_is_audio: restored_is_audio,
                    });
                    // Silent background update check shortly after window initializes
                    let p_upd = proxy_ipc.clone();
                    let info_arc = upd_info_ipc.clone();
                    thread::spawn(move || {
                        thread::sleep(std::time::Duration::from_millis(1500));
                        match updater::check_for_update() {
                            Ok(Some(info)) => {
                                if let Ok(mut g) = info_arc.lock() {
                                    *g = Some(info.clone());
                                }
                                let _ = p_upd.send_event(AppEvent::UpdateAvailable { info });
                            }
                            Ok(None) => {
                                let _ = p_upd.send_event(AppEvent::UpdateUpToDate {
                                    version: CURRENT_VERSION.to_string(),
                                    manual: false,
                                });
                            }
                            Err(_) => {}
                        }
                    });
                }
                IpcCmd::SaveConfig {
                    ui_lang,
                    asr_lang,
                    beam,
                    threads,
                    smart_merge,
                    hotwords,
                    translate_lang,
                    auto_translate,
                    download_video,
                    translate_engine,
                    ai_provider,
                    ai_base_url,
                    ai_model,
                    ai_api_key,
                    ai_context,
                } => {
                    let prev = load_config();
                    let cfg = AppConfig {
                        ui_lang,
                        asr_lang,
                        beam,
                        threads,
                        smart_merge,
                        hotwords,
                        translate_lang,
                        auto_translate,
                        download_video,
                        translate_engine: if translate_engine.is_empty() {
                            "google".to_string()
                        } else {
                            translate_engine
                        },
                        ai_provider: if ai_provider.is_empty() {
                            "gemini".to_string()
                        } else {
                            ai_provider
                        },
                        ai_base_url,
                        ai_model,
                        ai_api_key,
                        ai_context,
                        last_project_id: prev.last_project_id,
                        sub_style: prev.sub_style,
                    };
                    let _ = save_config(&cfg);
                }
                IpcCmd::PickFile => {
                    let p = proxy_ipc.clone();
                    let srv = server_ipc.clone();
                    thread::spawn(move || {
                        let picked = rfd::FileDialog::new()
                            .set_title("Select Video or Audio File")
                            .add_filter(
                                "Media",
                                &[
                                    "mp4", "mkv", "webm", "mov", "avi", "flv", "ts", "mp3", "wav",
                                    "m4a", "ogg", "opus", "flac", "aac",
                                ],
                            )
                            .add_filter("All Files", &["*"])
                            .pick_file();
                        if let Some(path) = picked {
                            let url = srv.set_media(path.clone());
                            let title = path
                                .file_name()
                                .and_then(|s| s.to_str())
                                .unwrap_or("media")
                                .to_string();
                            let _ = p.send_event(AppEvent::FileSelected {
                                path: path.to_string_lossy().to_string(),
                            });
                            let _ = p.send_event(AppEvent::MediaReady {
                                url,
                                is_audio: is_audio_only(&path),
                                title,
                            });
                        }
                    });
                }
                IpcCmd::PickSubtitle => {
                    let p = proxy_ipc.clone();
                    let out_arc = output_ipc.clone();
                    let proj_arc = proj_ipc.clone();
                    thread::spawn(move || {
                        let picked = rfd::FileDialog::new()
                            .set_title("Select Subtitle File (SRT / VTT)")
                            .add_filter("Subtitles", &["srt", "vtt"])
                            .add_filter("All Files", &["*"])
                            .pick_file();
                        if let Some(path) = picked {
                            handle_subtitle_import(path, &out_arc, &proj_arc, &p);
                        }
                    });
                }
                IpcCmd::LoadSubtitle { path } => {
                    let pb = PathBuf::from(&path);
                    handle_subtitle_import(pb, &output_ipc, &proj_ipc, &proxy_ipc);
                }
                IpcCmd::LoadMedia { path } => {
                    let pb = PathBuf::from(&path);
                    if pb.is_file() {
                        let url = server_ipc.set_media(pb.clone());
                        let title = pb
                            .file_name()
                            .and_then(|s| s.to_str())
                            .unwrap_or("media")
                            .to_string();
                        let _ = proxy_ipc.send_event(AppEvent::MediaReady {
                            url,
                            is_audio: is_audio_only(&pb),
                            title,
                        });
                    }
                }
                IpcCmd::Start {
                    mode,
                    input,
                    lang,
                    beam,
                    threads,
                    smart_merge,
                    hotwords,
                    translate_lang,
                    auto_translate,
                    download_video,
                    translate_engine,
                    ai_provider,
                    ai_base_url,
                    ai_model,
                    ai_api_key,
                    ai_context,
                } => {
                    cancel_ipc.store(false, Ordering::SeqCst);
                    let cancel_w = cancel_ipc.clone();
                    let output_w = output_ipc.clone();
                    let proj_w = proj_ipc.clone();
                    let p = proxy_ipc.clone();
                    let srv = server_ipc.clone();
                    let mdir = models_dir();
                    let input_mode_str = mode.clone();
                    let input_val = input.clone();
                    let tr_lang_saved = translate_lang.clone();
                    let params = TranscribeParams {
                        mode,
                        input,
                        lang,
                        beam,
                        threads,
                        hotwords,
                        smart_merge,
                        keep_video: download_video,
                    };
                    thread::spawn(move || {
                        let p_ev = p.clone();
                        let res = run_transcription(&params, &mdir, &cancel_w, move |ev| match ev {
                            WorkerEvent::Progress {
                                stage,
                                message,
                                percent,
                            } => {
                                let _ = p_ev.send_event(AppEvent::Progress {
                                    stage,
                                    message,
                                    percent,
                                });
                            }
                            WorkerEvent::LangDetected { lang, prob } => {
                                let _ = p_ev.send_event(AppEvent::LangDetected { lang, prob });
                            }
                            WorkerEvent::Cues {
                                new_cues,
                                words_count,
                                cues_count,
                                elapsed_s,
                                audio_pos_s,
                                audio_duration_s,
                            } => {
                                let _ = p_ev.send_event(AppEvent::Cues {
                                    new_cues,
                                    words_count,
                                    cues_count,
                                    elapsed_s,
                                    audio_pos_s,
                                    audio_duration_s,
                                });
                            }
                        });
                        match res {
                            Ok(mut out) => {
                                let cfg = load_config();
                                let proj_id = new_project_id();

                                // Copy downloaded temp URL videos permanently into project folder
                                if let Some(ref mp) = out.stats.media_path.clone() {
                                    let pb = PathBuf::from(mp);
                                    if pb.is_file() {
                                        let perm_path = copy_temp_media_to_project(&proj_id, &pb)
                                            .unwrap_or(pb);
                                        out.stats.media_path =
                                            Some(perm_path.to_string_lossy().to_string());
                                        let url = srv.set_media(perm_path.clone());
                                        let _ = p.send_event(AppEvent::MediaReady {
                                            url,
                                            is_audio: is_audio_only(&perm_path),
                                            title: out.stats.title.clone(),
                                        });
                                    }
                                }

                                let stats = out.stats.clone();
                                let cues = out.cues.clone();
                                if let Ok(mut guard) = output_w.lock() {
                                    *guard = Some(out);
                                }
                                if let Ok(mut pg) = proj_w.lock() {
                                    let mut proj = pg.take().unwrap_or_else(|| ProjectData {
                                        id: proj_id.clone(),
                                        sub_style: cfg.sub_style.clone(),
                                        ..Default::default()
                                    });
                                    proj.id = proj_id;
                                    proj.name = stats.title.clone();
                                    proj.input_mode = input_mode_str.clone();
                                    proj.url = if input_mode_str == "url" {
                                        input_val.clone()
                                    } else {
                                        String::new()
                                    };
                                    proj.media_path = stats.media_path.clone();
                                    proj.stats = Some(stats.clone());
                                    proj.cues = cues.clone();
                                    proj.translate_lang = tr_lang_saved.clone();
                                    proj.tr_status = String::new();
                                    *pg = Some(proj);
                                }
                                persist_active_project(&proj_w, &p);

                                let _ = p.send_event(AppEvent::Done {
                                    stats: stats.clone(),
                                    cues,
                                    languages: language_catalog_status(&mdir),
                                    cached_bytes: total_cached_bytes(&mdir),
                                });
                                if auto_translate
                                    && !translate_lang.trim().is_empty()
                                    && !cancel_w.load(Ordering::Relaxed)
                                    && translate::normalize_fx_code(&stats.detected_lang)
                                        != translate::normalize_fx_code(&translate_lang)
                                {
                                    let opts = TranslateOptions {
                                        engine: if translate_engine.is_empty() {
                                            "google".to_string()
                                        } else {
                                            translate_engine
                                        },
                                        target_lang: translate_lang,
                                        ai_provider: if ai_provider.is_empty() {
                                            "gemini".to_string()
                                        } else {
                                            ai_provider
                                        },
                                        ai_base_url,
                                        ai_model,
                                        ai_api_key,
                                        ai_context,
                                    };
                                    spawn_translation_job(opts, None, cancel_w, output_w, proj_w, p);
                                }
                            }
                            Err(msg) => {
                                let _ = p.send_event(AppEvent::Error { message: msg });
                            }
                        }
                    });
                }
                IpcCmd::Translate {
                    target_lang,
                    source_lang,
                    translate_engine,
                    ai_provider,
                    ai_base_url,
                    ai_model,
                    ai_api_key,
                    ai_context,
                } => {
                    cancel_ipc.store(false, Ordering::SeqCst);
                    let opts = TranslateOptions {
                        engine: if translate_engine.is_empty() {
                            "google".to_string()
                        } else {
                            translate_engine
                        },
                        target_lang,
                        ai_provider: if ai_provider.is_empty() {
                            "gemini".to_string()
                        } else {
                            ai_provider
                        },
                        ai_base_url,
                        ai_model,
                        ai_api_key,
                        ai_context,
                    };
                    spawn_translation_job(
                        opts,
                        source_lang,
                        cancel_ipc.clone(),
                        output_ipc.clone(),
                        proj_ipc.clone(),
                        proxy_ipc.clone(),
                    );
                }
                IpcCmd::UpdateCue {
                    id,
                    text,
                    translation,
                } => {
                    let mut changed = false;
                    if let Ok(mut guard) = output_ipc.lock() {
                        if let Some(ref mut out) = *guard {
                            if let Some(c) = out.cues.iter_mut().find(|x| x.id == id) {
                                if let Some(ref t) = text {
                                    c.text = t.clone();
                                    changed = true;
                                }
                                if let Some(ref tr) = translation {
                                    c.translation = Some(tr.clone());
                                    changed = true;
                                }
                            }
                        }
                    }
                    if changed {
                        if let Ok(mut pg) = proj_ipc.lock() {
                            if let Some(ref mut proj) = *pg {
                                if let Some(c) = proj.cues.iter_mut().find(|x| x.id == id) {
                                    if let Some(t) = text {
                                        c.text = t;
                                    }
                                    if let Some(tr) = translation {
                                        c.translation = Some(tr);
                                    }
                                }
                            }
                        }
                        persist_active_project(&proj_ipc, &proxy_ipc);
                    }
                }
                IpcCmd::SetFullscreen { enabled } => {
                    let _ = proxy_ipc.send_event(AppEvent::Fullscreen { enabled });
                }
                IpcCmd::Cancel => {
                    cancel_ipc.store(true, Ordering::SeqCst);
                }
                IpcCmd::SaveFile { format, variant } => {
                    let snapshot = output_ipc.lock().ok().and_then(|g| g.clone());
                    let Some(out) = snapshot else {
                        let _ = proxy_ipc.send_event(AppEvent::Toast {
                            message: "Nothing to save yet.".to_string(),
                        });
                        return;
                    };
                    let mode = ExportMode::from_str_lossy(variant.as_deref().unwrap_or("original"));
                    let p = proxy_ipc.clone();
                    thread::spawn(move || {
                        let base_name = sanitize_filename(&out.stats.title);
                        let suffix = match mode {
                            ExportMode::Original => out.stats.detected_lang.clone(),
                            ExportMode::Translated => "translated".to_string(),
                            ExportMode::Bilingual => "bilingual".to_string(),
                        };
                        let ext = match format.as_str() {
                            "vtt" => "vtt",
                            "txt" => "txt",
                            "json" => "json",
                            _ => "srt",
                        };
                        let suggested = format!("{base_name}.{suffix}.{ext}");
                        let Some(save_path) = rfd::FileDialog::new()
                            .set_title("Save Transcript")
                            .set_file_name(&suggested)
                            .add_filter(ext.to_ascii_uppercase(), &[ext])
                            .save_file()
                        else {
                            return;
                        };
                        let write_res = match ext {
                            "vtt" => write_utf8_bom(&save_path, &format_vtt_mode(&out.cues, mode)),
                            "txt" => write_utf8_bom(&save_path, &format_txt_mode(&out.cues, mode)),
                            "json" => serde_json::to_string_pretty(&out)
                                .map_err(|e| e.to_string())
                                .and_then(|j| {
                                    fs::write(&save_path, j).map_err(|e| e.to_string())
                                }),
                            _ => write_utf8_bom(&save_path, &format_srt_mode(&out.cues, mode)),
                        };
                        match write_res {
                            Ok(()) => {
                                let _ = p.send_event(AppEvent::Toast {
                                    message: format!("Saved: {}", save_path.display()),
                                });
                            }
                            Err(e) => {
                                let _ = p.send_event(AppEvent::Error { message: e });
                            }
                        }
                    });
                }
                IpcCmd::OpenSubtitleEdit { variant } => {
                    let snapshot = output_ipc.lock().ok().and_then(|g| g.clone());
                    let Some(out) = snapshot else {
                        let _ = proxy_ipc.send_event(AppEvent::Toast {
                            message: "No subtitles to open yet.".to_string(),
                        });
                        return;
                    };
                    let mode = ExportMode::from_str_lossy(variant.as_deref().unwrap_or("original"));
                    let base = sanitize_filename(&out.stats.title);
                    let suffix = match mode {
                        ExportMode::Original => out.stats.detected_lang.clone(),
                        ExportMode::Translated => "translated".to_string(),
                        ExportMode::Bilingual => "bilingual".to_string(),
                    };
                    let srt_name = format!("{base}.{suffix}.srt");
                    let target_path = out
                        .stats
                        .source_path
                        .as_deref()
                        .map(PathBuf::from)
                        .and_then(|p| p.parent().map(|d| d.join(&srt_name)))
                        .unwrap_or_else(|| {
                            let td = std::env::temp_dir().join("tinyasr_studio");
                            let _ = fs::create_dir_all(&td);
                            td.join(&srt_name)
                        });
                    if let Err(e) = write_utf8_bom(&target_path, &format_srt_mode(&out.cues, mode)) {
                        let _ = proxy_ipc.send_event(AppEvent::Error { message: e });
                        return;
                    }
                    if let Some(se_exe) = find_executable("SubtitleEdit") {
                        match Command::new(&se_exe).arg(&target_path).spawn() {
                            Ok(_) => {
                                let _ = proxy_ipc.send_event(AppEvent::Toast {
                                    message: "Opened in Subtitle Edit.".to_string(),
                                });
                            }
                            Err(e) => {
                                let _ = proxy_ipc.send_event(AppEvent::Error {
                                    message: format!("Failed to launch Subtitle Edit: {e}"),
                                });
                            }
                        }
                    } else if let Err(e) = open_with_default_app(&target_path) {
                        let _ = proxy_ipc.send_event(AppEvent::Error { message: e });
                    }
                }
                IpcCmd::OpenModelsDir => {
                    open_in_file_manager(&models_dir());
                }
                IpcCmd::CheckUpdate { manual } => {
                    let p_upd = proxy_ipc.clone();
                    let info_arc = upd_info_ipc.clone();
                    thread::spawn(move || match updater::check_for_update() {
                        Ok(Some(info)) => {
                            if let Ok(mut g) = info_arc.lock() {
                                *g = Some(info.clone());
                            }
                            let _ = p_upd.send_event(AppEvent::UpdateAvailable { info });
                        }
                        Ok(None) => {
                            let _ = p_upd.send_event(AppEvent::UpdateUpToDate {
                                version: CURRENT_VERSION.to_string(),
                                manual,
                            });
                        }
                        Err(message) => {
                            let _ = p_upd.send_event(AppEvent::UpdateError { message, manual });
                        }
                    });
                }
                IpcCmd::CancelUpdate => {
                    upd_cancel_ipc.store(true, Ordering::SeqCst);
                }
                IpcCmd::OpenReleasePage { url } => {
                    if url.starts_with("https://github.com/b1mabrouk/tinyasr-studio") {
                        #[cfg(target_os = "windows")]
                        {
                            let _ = Command::new("cmd")
                                .args(["/C", "start", "", &url])
                                .spawn();
                        }
                        #[cfg(not(target_os = "windows"))]
                        {
                            let _ = open_with_default_app(std::path::Path::new(&url));
                        }
                    }
                }
                IpcCmd::StartUpdate => {
                    let info_opt = upd_info_ipc.lock().ok().and_then(|g| g.clone());
                    let Some(info) = info_opt else {
                        let _ = proxy_ipc.send_event(AppEvent::UpdateError {
                            message: "No update available.".to_string(),
                            manual: true,
                        });
                        return;
                    };
                    if !info.can_auto_install {
                        #[cfg(not(target_os = "windows"))]
                        {
                            let _ = open_with_default_app(std::path::Path::new(&info.release_url));
                        }
                        return;
                    }
                    upd_cancel_ipc.store(false, Ordering::SeqCst);
                    let cancel_w = upd_cancel_ipc.clone();
                    let p_upd = proxy_ipc.clone();
                    thread::spawn(move || {
                        let p_prog = p_upd.clone();
                        match updater::download_installer(&info, &cancel_w, move |pct, dl, tot| {
                            let _ = p_prog.send_event(AppEvent::UpdateProgress {
                                percent: pct,
                                downloaded_bytes: dl,
                                total_bytes: tot,
                            });
                        }) {
                            Ok(setup_path) => match updater::launch_windows_installer(&setup_path) {
                                Ok(()) => {
                                    let _ = p_upd.send_event(AppEvent::ExitForUpdate);
                                }
                                Err(message) => {
                                    let _ = p_upd.send_event(AppEvent::UpdateError {
                                        message,
                                        manual: true,
                                    });
                                }
                            },
                            Err(message) => {
                                let _ = p_upd.send_event(AppEvent::UpdateError {
                                    message,
                                    manual: true,
                                });
                            }
                        }
                    });
                }
                IpcCmd::NewProject => {
                    cancel_ipc.store(true, Ordering::SeqCst);
                    if let Ok(mut og) = output_ipc.lock() {
                        *og = None;
                    }
                    if let Ok(mut pg) = proj_ipc.lock() {
                        *pg = None;
                    }
                    let mut cfg = load_config();
                    cfg.last_project_id = String::new();
                    let _ = save_config(&cfg);
                    let _ = proxy_ipc.send_event(AppEvent::ProjectCleared);
                    let _ = proxy_ipc.send_event(AppEvent::ProjectsUpdated {
                        projects: list_projects(),
                        active_id: None,
                    });
                }
                IpcCmd::OpenProject { id } => {
                    match load_project(&id) {
                        Ok(proj) => {
                            let mut media_url = None;
                            let mut is_audio = false;
                            if let Some(ref mp) = proj.media_path {
                                let pb = PathBuf::from(mp);
                                if pb.is_file() {
                                    media_url = Some(server_ipc.set_media(pb.clone()));
                                    is_audio = is_audio_only(&pb);
                                }
                            }
                            if let Ok(mut og) = output_ipc.lock() {
                                *og = Some(TranscribeOutput {
                                    stats: proj.stats.clone().unwrap_or_else(|| TranscribeStats {
                                        title: proj.name.clone(),
                                        media_path: proj.media_path.clone(),
                                        cues_count: proj.cues.len(),
                                        ..Default::default()
                                    }),
                                    cues: proj.cues.clone(),
                                    words: Vec::new(),
                                });
                            }
                            if let Ok(mut pg) = proj_ipc.lock() {
                                *pg = Some(proj.clone());
                            }
                            let mut cfg = load_config();
                            cfg.last_project_id = proj.id.clone();
                            cfg.sub_style = proj.sub_style.clone();
                            let _ = save_config(&cfg);
                            let _ = proxy_ipc.send_event(AppEvent::ProjectLoaded {
                                project: proj.clone(),
                                media_url,
                                is_audio,
                            });
                            let _ = proxy_ipc.send_event(AppEvent::ProjectsUpdated {
                                projects: list_projects(),
                                active_id: Some(proj.id),
                            });
                        }
                        Err(message) => {
                            let _ = proxy_ipc.send_event(AppEvent::Error { message });
                        }
                    }
                }
                IpcCmd::DeleteProject { id } => {
                    if let Err(message) = delete_project(&id) {
                        let _ = proxy_ipc.send_event(AppEvent::Error { message });
                        return;
                    }
                    let mut was_active = false;
                    if let Ok(mut pg) = proj_ipc.lock() {
                        if pg.as_ref().is_some_and(|p| p.id == id) {
                            *pg = None;
                            was_active = true;
                        }
                    }
                    let mut cfg = load_config();
                    if cfg.last_project_id == id {
                        cfg.last_project_id = String::new();
                        let _ = save_config(&cfg);
                    }
                    if was_active {
                        if let Ok(mut og) = output_ipc.lock() {
                            *og = None;
                        }
                        let _ = proxy_ipc.send_event(AppEvent::ProjectCleared);
                    }
                    let active_id = proj_ipc
                        .lock()
                        .ok()
                        .and_then(|g| g.as_ref().map(|p| p.id.clone()));
                    let _ = proxy_ipc.send_event(AppEvent::ProjectsUpdated {
                        projects: list_projects(),
                        active_id,
                    });
                }
                IpcCmd::RenameProject { id, name } => match rename_project(&id, &name) {
                    Ok(summary) => {
                        if let Ok(mut pg) = proj_ipc.lock() {
                            if let Some(ref mut p) = *pg {
                                if p.id == id {
                                    p.name = summary.name.clone();
                                }
                            }
                        }
                        let active_id = proj_ipc
                            .lock()
                            .ok()
                            .and_then(|g| g.as_ref().map(|p| p.id.clone()));
                        let _ = proxy_ipc.send_event(AppEvent::ProjectsUpdated {
                            projects: list_projects(),
                            active_id,
                        });
                    }
                    Err(message) => {
                        let _ = proxy_ipc.send_event(AppEvent::Error { message });
                    }
                },
                IpcCmd::UpdateSubStyle { style } => {
                    let mut cfg = load_config();
                    cfg.sub_style = style.clone();
                    let _ = save_config(&cfg);
                    if let Ok(mut pg) = proj_ipc.lock() {
                        if let Some(ref mut proj) = *pg {
                            proj.sub_style = style;
                        }
                    }
                    persist_active_project(&proj_ipc, &proxy_ipc);
                }
                IpcCmd::ImportFont => {
                    let p = proxy_ipc.clone();
                    let srv = server_ipc.clone();
                    thread::spawn(move || {
                        let picked = rfd::FileDialog::new()
                            .set_title("Import Font File (.ttf / .otf)")
                            .add_filter("Font Files", &["ttf", "otf"])
                            .pick_file();
                        let Some(path) = picked else {
                            return;
                        };
                        match import_custom_font(&path, &srv) {
                            Ok(opt) => {
                                let fonts = list_available_fonts(&srv);
                                let _ = p.send_event(AppEvent::FontsUpdated {
                                    fonts,
                                    selected_family: Some(opt.family.clone()),
                                });
                                let _ = p.send_event(AppEvent::Toast {
                                    message: format!("Font imported: {}", opt.family),
                                });
                            }
                            Err(message) => {
                                let _ = p.send_event(AppEvent::Error { message });
                            }
                        }
                    });
                }
                IpcCmd::BurnVideo {
                    variant,
                    style,
                    crf,
                    preset,
                } => {
                    let snapshot = output_ipc.lock().ok().and_then(|g| g.clone());
                    let Some(out) = snapshot else {
                        let _ = proxy_ipc.send_event(AppEvent::BurnError {
                            message: "No transcript available to burn.".to_string(),
                        });
                        return;
                    };
                    let media_opt = out
                        .stats
                        .media_path
                        .clone()
                        .or_else(|| {
                            proj_ipc
                                .lock()
                                .ok()
                                .and_then(|g| g.as_ref().and_then(|p| p.media_path.clone()))
                        });
                    let Some(media_str) = media_opt else {
                        let _ = proxy_ipc.send_event(AppEvent::BurnError {
                            message: "No video loaded for burn-in.".to_string(),
                        });
                        return;
                    };
                    let media_path = PathBuf::from(media_str);
                    if !media_path.is_file() || is_audio_only(&media_path) {
                        let _ = proxy_ipc.send_event(AppEvent::BurnError {
                            message: "A valid video file is required for burn-in.".to_string(),
                        });
                        return;
                    }
                    burn_cancel_ipc.store(false, Ordering::SeqCst);
                    let cancel_w = burn_cancel_ipc.clone();
                    let p = proxy_ipc.clone();
                    let base = sanitize_filename(&out.stats.title);
                    thread::spawn(move || {
                        let suggested = format!("{base}.subtitled.mp4");
                        let Some(save_path) = rfd::FileDialog::new()
                            .set_title("Save Video with Burned Subtitles")
                            .set_file_name(&suggested)
                            .add_filter("MP4 Video", &["mp4"])
                            .save_file()
                        else {
                            let _ = p.send_event(AppEvent::BurnError {
                                message: "Cancelled.".to_string(),
                            });
                            return;
                        };
                        let opts = BurnOptions {
                            variant,
                            style,
                            crf,
                            preset,
                        };
                        let p_prog = p.clone();
                        match burn_subtitles_to_video(
                            &media_path,
                            &out.cues,
                            &opts,
                            &save_path,
                            &cancel_w,
                            move |pct, msg| {
                                let _ = p_prog.send_event(AppEvent::BurnProgress {
                                    percent: pct,
                                    message: msg.to_string(),
                                });
                            },
                        ) {
                            Ok(()) => {
                                let _ = p.send_event(AppEvent::BurnDone {
                                    path: save_path.to_string_lossy().to_string(),
                                });
                            }
                            Err(message) => {
                                let _ = p.send_event(AppEvent::BurnError { message });
                            }
                        }
                    });
                }
                IpcCmd::CancelBurn => {
                    burn_cancel_ipc.store(true, Ordering::SeqCst);
                }
                IpcCmd::OpenPathFolder { path } => {
                    let pb = PathBuf::from(&path);
                    let dir = pb.parent().unwrap_or(&pb);
                    open_in_file_manager(dir);
                }
            }
        })
        .with_drag_drop_handler(move |event| {
            match event {
                DragDropEvent::Enter { .. } | DragDropEvent::Over { .. } => {
                    let _ = proxy_dd.send_event(AppEvent::DragHover { active: true });
                }
                DragDropEvent::Leave => {
                    let _ = proxy_dd.send_event(AppEvent::DragHover { active: false });
                }
                DragDropEvent::Drop { paths, .. } => {
                    let _ = proxy_dd.send_event(AppEvent::DragHover { active: false });
                    let mut loaded_media = false;
                    let mut loaded_sub = false;
                    for p in &paths {
                        if !loaded_sub && is_subtitle_file(p) {
                            handle_subtitle_import(p.clone(), &output_dd, &proj_dd, &proxy_dd);
                            loaded_sub = true;
                        } else if !loaded_media && !is_subtitle_file(p) {
                            let url = server_dd.set_media(p.clone());
                            let title = p
                                .file_name()
                                .and_then(|s| s.to_str())
                                .unwrap_or("media")
                                .to_string();
                            let _ = proxy_dd.send_event(AppEvent::FileSelected {
                                path: p.to_string_lossy().to_string(),
                            });
                            let _ = proxy_dd.send_event(AppEvent::MediaReady {
                                url,
                                is_audio: is_audio_only(p),
                                title,
                            });
                            loaded_media = true;
                        }
                    }
                }
                _ => {}
            }
            false
        })
        .build(&window);

    let webview = match webview_res {
        Ok(wv) => wv,
        Err(e) => {
            let msg = format!(
                "Failed to initialize WebView2/WebKit:\n{e}\n\n\
                 On Windows, ensure Microsoft Edge WebView2 Runtime is installed:\n\
                 https://developer.microsoft.com/microsoft-edge/webview2/"
            );
            let _ = fs::write(startup_log_path(), &msg);
            let _ = rfd::MessageDialog::new()
                .set_level(rfd::MessageLevel::Error)
                .set_title("TinyASR Studio — Startup Error")
                .set_description(&msg)
                .show();
            std::process::exit(1);
        }
    };

    event_loop.run(move |event, _, control_flow| {
        let _ = &web_context;
        *control_flow = ControlFlow::Wait;
        match event {
            Event::NewEvents(StartCause::Init) => {}
            Event::UserEvent(app_ev) => match app_ev {
                AppEvent::Fullscreen { enabled } => {
                    window.set_fullscreen(if enabled {
                        Some(Fullscreen::Borderless(None))
                    } else {
                        None
                    });
                }
                AppEvent::ExitForUpdate => {
                    cancel_flag.store(true, Ordering::SeqCst);
                    *control_flow = ControlFlow::Exit;
                }
                other => {
                    eval_event(&webview, &other);
                }
            },
            Event::WindowEvent {
                event: WindowEvent::CloseRequested,
                ..
            } => {
                cancel_flag.store(true, Ordering::SeqCst);
                *control_flow = ControlFlow::Exit;
            }
            _ => {}
        }
    });
}

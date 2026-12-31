#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod config;
mod media;
mod models;
mod transcribe;

use config::{load_config, models_dir, save_config, startup_log_path, webview_data_dir, AppConfig};
use media::{find_executable, open_in_file_manager, open_with_default_app, sanitize_filename};
use models::{language_catalog_status, total_cached_bytes, LangStatus};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use tao::dpi::LogicalSize;
use tao::event::{Event, StartCause, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoopBuilder};
use tao::window::{Icon, WindowBuilder};
use transcribe::{
    format_srt, format_txt, format_vtt, run_transcription, write_utf8_bom, Cue, TranscribeOutput,
    TranscribeParams, TranscribeStats, WorkerEvent,
};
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
    },
    #[serde(rename = "pick_file")]
    PickFile,
    #[serde(rename = "start")]
    Start {
        mode: String,
        input: String,
        lang: String,
        beam: usize,
        threads: usize,
        smart_merge: bool,
        hotwords: String,
    },
    #[serde(rename = "update_cue")]
    UpdateCue { id: usize, text: String },
    #[serde(rename = "cancel")]
    Cancel,
    #[serde(rename = "save_file")]
    SaveFile { format: String },
    #[serde(rename = "open_subtitle_edit")]
    OpenSubtitleEdit,
    #[serde(rename = "open_models_dir")]
    OpenModelsDir,
}

#[derive(Clone, Debug, Serialize)]
#[serde(tag = "type")]
enum AppEvent {
    #[serde(rename = "init")]
    Init {
        languages: Vec<LangStatus>,
        cached_bytes: u64,
        cpu_threads: usize,
        has_ffmpeg: bool,
        has_ytdlp: bool,
        has_subtitle_edit: bool,
        config: AppConfig,
    },
    #[serde(rename = "file_selected")]
    FileSelected { path: String },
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
    #[serde(rename = "error")]
    Error { message: String },
    #[serde(rename = "toast")]
    Toast { message: String },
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

fn run_cli(args: &[String]) -> Result<(), String> {
    let mut input: Option<String> = None;
    let mut lang = String::from("auto");
    let mut out_path: Option<PathBuf> = None;
    let mut stats_out: Option<PathBuf> = None;
    let mut custom_models_dir: Option<PathBuf> = None;
    let mut hotwords = String::new();
    let mut beam = tinyasr::DEFAULT_BEAM;
    let mut smart_merge = true;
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
        "Usage: tinyasr-studio --cli <file_or_url> --lang <auto|en|ar|tr|...> --out <file.srt|vtt|txt|json> [--threads N] [--beam 4|1] [--hotwords \"a,b\"] [--no-merge] [--models-dir DIR]".to_string()
    })?;
    let out = out_path.ok_or_else(|| "Missing required --out <path>".to_string())?;
    let mode = if input.starts_with("http://") || input.starts_with("https://") {
        "url".to_string()
    } else {
        "file".to_string()
    };
    let mdir = custom_models_dir.unwrap_or_else(models_dir);
    let params = TranscribeParams {
        mode,
        input,
        lang,
        beam,
        threads,
        hotwords,
        smart_merge,
    };
    let cancel = AtomicBool::new(false);
    let output = run_transcription(&params, &mdir, &cancel, |_| {})?;
    let ext = out
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("srt")
        .to_ascii_lowercase();
    match ext.as_str() {
        "vtt" => write_utf8_bom(&out, &format_vtt(&output.cues))?,
        "txt" => write_utf8_bom(&out, &format_txt(&output.cues))?,
        "json" => {
            let j = serde_json::to_string_pretty(&output).map_err(|e| e.to_string())?;
            fs::write(&out, j).map_err(|e| e.to_string())?;
        }
        _ => write_utf8_bom(&out, &format_srt(&output.cues))?,
    }
    if let Some(sp) = stats_out {
        let j = serde_json::to_string_pretty(&output.stats).map_err(|e| e.to_string())?;
        fs::write(&sp, j).map_err(|e| e.to_string())?;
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
                     Options:\n  --threads N     Worker threads (default: auto up to 8)\n  --beam 4|1      Beam width (4 = accuracy, 1 = fastest)\n  --hotwords STR  Comma-separated context hotwords\n  --no-merge      Disable Smart Subtitle Merge\n  --models-dir P  Override models cache directory\n  --stats-out P   Write stats JSON to path",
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
            _ => {}
        }
    }

    let event_loop = EventLoopBuilder::<AppEvent>::with_user_event().build();
    let proxy = event_loop.create_proxy();

    let app_icon = Icon::from_rgba(ICON_RGBA.to_vec(), 64, 64).ok();
    let window = WindowBuilder::new()
        .with_title("TinyASR Studio")
        .with_window_icon(app_icon)
        .with_inner_size(LogicalSize::new(1160.0, 790.0))
        .with_min_inner_size(LogicalSize::new(880.0, 640.0))
        .build(&event_loop)
        .expect("Failed to create window");

    let cancel_flag = Arc::new(AtomicBool::new(false));
    let last_output: Arc<Mutex<Option<TranscribeOutput>>> = Arc::new(Mutex::new(None));

    let proxy_ipc = proxy.clone();
    let cancel_ipc = cancel_flag.clone();
    let output_ipc = last_output.clone();
    let proxy_dd = proxy.clone();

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
                    let cpu_threads = thread::available_parallelism()
                        .map(|n| n.get())
                        .unwrap_or(4);
                    let _ = proxy_ipc.send_event(AppEvent::Init {
                        languages: language_catalog_status(&mdir),
                        cached_bytes: total_cached_bytes(&mdir),
                        cpu_threads,
                        has_ffmpeg: find_executable("ffmpeg").is_some(),
                        has_ytdlp: find_executable("yt-dlp").is_some(),
                        has_subtitle_edit: find_executable("SubtitleEdit").is_some(),
                        config: load_config(),
                    });
                }
                IpcCmd::SaveConfig {
                    ui_lang,
                    asr_lang,
                    beam,
                    threads,
                    smart_merge,
                    hotwords,
                } => {
                    let cfg = AppConfig {
                        ui_lang,
                        asr_lang,
                        beam,
                        threads,
                        smart_merge,
                        hotwords,
                    };
                    let _ = save_config(&cfg);
                }
                IpcCmd::PickFile => {
                    let p = proxy_ipc.clone();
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
                            let _ = p.send_event(AppEvent::FileSelected {
                                path: path.to_string_lossy().to_string(),
                            });
                        }
                    });
                }
                IpcCmd::Start {
                    mode,
                    input,
                    lang,
                    beam,
                    threads,
                    smart_merge,
                    hotwords,
                } => {
                    cancel_ipc.store(false, Ordering::SeqCst);
                    let cancel_w = cancel_ipc.clone();
                    let output_w = output_ipc.clone();
                    let p = proxy_ipc.clone();
                    let mdir = models_dir();
                    let params = TranscribeParams {
                        mode,
                        input,
                        lang,
                        beam,
                        threads,
                        hotwords,
                        smart_merge,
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
                            Ok(out) => {
                                let stats = out.stats.clone();
                                let cues = out.cues.clone();
                                if let Ok(mut guard) = output_w.lock() {
                                    *guard = Some(out);
                                }
                                let _ = p.send_event(AppEvent::Done {
                                    stats,
                                    cues,
                                    languages: language_catalog_status(&mdir),
                                    cached_bytes: total_cached_bytes(&mdir),
                                });
                            }
                            Err(msg) => {
                                let _ = p.send_event(AppEvent::Error { message: msg });
                            }
                        }
                    });
                }
                IpcCmd::UpdateCue { id, text } => {
                    if let Ok(mut guard) = output_ipc.lock() {
                        if let Some(ref mut out) = *guard {
                            if let Some(c) = out.cues.iter_mut().find(|x| x.id == id) {
                                c.text = text;
                            }
                        }
                    }
                }
                IpcCmd::Cancel => {
                    cancel_ipc.store(true, Ordering::SeqCst);
                }
                IpcCmd::SaveFile { format } => {
                    let snapshot = output_ipc.lock().ok().and_then(|g| g.clone());
                    let Some(out) = snapshot else {
                        let _ = proxy_ipc.send_event(AppEvent::Toast {
                            message: "Nothing to save yet.".to_string(),
                        });
                        return;
                    };
                    let p = proxy_ipc.clone();
                    thread::spawn(move || {
                        let base_name = sanitize_filename(&out.stats.title);
                        let lang = &out.stats.detected_lang;
                        let ext = match format.as_str() {
                            "vtt" => "vtt",
                            "txt" => "txt",
                            "json" => "json",
                            _ => "srt",
                        };
                        let suggested = format!("{base_name}.{lang}.{ext}");
                        let Some(save_path) = rfd::FileDialog::new()
                            .set_title("Save Transcript")
                            .set_file_name(&suggested)
                            .add_filter(ext.to_ascii_uppercase(), &[ext])
                            .save_file()
                        else {
                            return;
                        };
                        let write_res = match ext {
                            "vtt" => write_utf8_bom(&save_path, &format_vtt(&out.cues)),
                            "txt" => write_utf8_bom(&save_path, &format_txt(&out.cues)),
                            "json" => serde_json::to_string_pretty(&out)
                                .map_err(|e| e.to_string())
                                .and_then(|j| {
                                    fs::write(&save_path, j).map_err(|e| e.to_string())
                                }),
                            _ => write_utf8_bom(&save_path, &format_srt(&out.cues)),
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
                IpcCmd::OpenSubtitleEdit => {
                    let snapshot = output_ipc.lock().ok().and_then(|g| g.clone());
                    let Some(out) = snapshot else {
                        let _ = proxy_ipc.send_event(AppEvent::Toast {
                            message: "No subtitles to open yet.".to_string(),
                        });
                        return;
                    };
                    let base = sanitize_filename(&out.stats.title);
                    let srt_name = format!("{base}.{}.srt", out.stats.detected_lang);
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
                    if let Err(e) = write_utf8_bom(&target_path, &format_srt(&out.cues)) {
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
                    if let Some(first) = paths.first() {
                        let _ = proxy_dd.send_event(AppEvent::FileSelected {
                            path: first.to_string_lossy().to_string(),
                        });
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
            Event::UserEvent(app_ev) => {
                eval_event(&webview, &app_ev);
            }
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

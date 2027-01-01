use crate::config::{fonts_dir, SubtitleStyle};
use crate::media::{configure_hidden, find_executable};
use crate::server::MediaServer;
use crate::transcribe::{Cue, ExportMode};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::fs;
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct FontOption {
    pub family: String,
    pub label: String,
    pub source: String, // "custom" | "system"
    pub file_path: Option<String>,
    pub web_url: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct BurnOptions {
    pub variant: String,
    pub style: SubtitleStyle,
    pub crf: u8,
    pub preset: String,
}

fn read_u16_be(data: &[u8], off: usize) -> Option<u16> {
    let b = data.get(off..off + 2)?;
    Some(u16::from_be_bytes([b[0], b[1]]))
}

fn read_u32_be(data: &[u8], off: usize) -> Option<u32> {
    let b = data.get(off..off + 4)?;
    Some(u32::from_be_bytes([b[0], b[1], b[2], b[3]]))
}

/// Pure-Rust TrueType/OpenType `name` table parser extracting the font family name.
/// Prefers Typographic Family (NameID 16) over Font Family (NameID 1), and Windows
/// Unicode BMP (platform 3, encoding 1) over Macintosh Roman (platform 1, encoding 0).
pub fn parse_ttf_family_name(bytes: &[u8]) -> Option<String> {
    if bytes.len() < 12 {
        return None;
    }
    let sfnt = read_u32_be(bytes, 0)?;
    // Accept TTF (0x00010000), 'true' (0x74727565), or CFF/OTF 'OTTO' (0x4F54544F).
    // If TTC ('ttcf'), point to first font offset.
    let base_off = if sfnt == 0x7474_6366 {
        let count = read_u32_be(bytes, 8)?;
        if count == 0 {
            return None;
        }
        read_u32_be(bytes, 12)? as usize
    } else {
        0usize
    };

    let num_tables = read_u16_be(bytes, base_off + 4)? as usize;
    let mut name_table_off: Option<usize> = None;
    let mut name_table_len: usize = 0;

    for i in 0..num_tables {
        let rec = base_off + 12 + i * 16;
        let tag = bytes.get(rec..rec + 4)?;
        if tag == b"name" {
            let off = read_u32_be(bytes, rec + 8)? as usize;
            let len = read_u32_be(bytes, rec + 12)? as usize;
            name_table_off = Some(off);
            name_table_len = len;
            break;
        }
    }

    let table_off = name_table_off?;
    let table_end = table_off.checked_add(name_table_len)?.min(bytes.len());
    let tbl = bytes.get(table_off..table_end)?;
    if tbl.len() < 6 {
        return None;
    }
    let count = read_u16_be(tbl, 2)? as usize;
    let str_storage = read_u16_be(tbl, 4)? as usize;

    let mut best_id16_win: Option<String> = None;
    let mut best_id1_win: Option<String> = None;
    let mut best_mac: Option<String> = None;

    for i in 0..count {
        let rec = 6 + i * 12;
        if rec + 12 > tbl.len() {
            break;
        }
        let platform = read_u16_be(tbl, rec)?;
        let encoding = read_u16_be(tbl, rec + 2)?;
        let lang = read_u16_be(tbl, rec + 4)?;
        let name_id = read_u16_be(tbl, rec + 6)?;
        let len = read_u16_be(tbl, rec + 8)? as usize;
        let str_off = read_u16_be(tbl, rec + 10)? as usize;

        if name_id != 1 && name_id != 16 {
            continue;
        }
        let start = str_storage.checked_add(str_off)?;
        let end = start.checked_add(len)?;
        let raw = tbl.get(start..end)?;

        if platform == 3 && (encoding == 1 || encoding == 10) {
            if raw.len() % 2 != 0 {
                continue;
            }
            let units: Vec<u16> = raw
                .chunks_exact(2)
                .map(|c| u16::from_be_bytes([c[0], c[1]]))
                .collect();
            let decoded = String::from_utf16_lossy(&units).trim().to_string();
            if decoded.is_empty() {
                continue;
            }
            let is_en = lang == 0x0409;
            if name_id == 16 && (best_id16_win.is_none() || is_en) {
                best_id16_win = Some(decoded);
            } else if name_id == 1 && (best_id1_win.is_none() || is_en) {
                best_id1_win = Some(decoded);
            }
        } else if platform == 1 && encoding == 0 && best_mac.is_none() {
            let decoded: String = raw
                .iter()
                .filter(|b| (0x20..0x7F).contains(*b))
                .map(|b| *b as char)
                .collect();
            let trimmed = decoded.trim().to_string();
            if !trimmed.is_empty() {
                best_mac = Some(trimmed);
            }
        }
    }

    best_id16_win.or(best_id1_win).or(best_mac)
}

fn read_font_family_from_path(path: &Path) -> Option<String> {
    // Only read up to 256 KB to locate the name table quickly; retry full read if needed.
    let mut file = fs::File::open(path).ok()?;
    let mut buf = vec![0u8; 262_144];
    let n = file.read(&mut buf).ok()?;
    buf.truncate(n);
    if let Some(name) = parse_ttf_family_name(&buf) {
        return Some(name);
    }
    let meta = file.metadata().ok()?;
    if meta.len() > 262_144 && meta.len() <= 20_000_000 {
        let full = fs::read(path).ok()?;
        return parse_ttf_family_name(&full);
    }
    None
}

pub fn import_custom_font(src: &Path, media_server: &MediaServer) -> Result<FontOption, String> {
    let ext = src
        .extension()
        .and_then(|s| s.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();
    if ext != "ttf" && ext != "otf" {
        return Err("Only .ttf and .otf font files are supported.".to_string());
    }
    let orig_name = src
        .file_name()
        .and_then(|s| s.to_str())
        .ok_or_else(|| "Invalid font filename.".to_string())?;
    let safe_name: String = orig_name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '.' || c == '_' || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect();
    let dest = fonts_dir().join(&safe_name);
    if dest != src {
        fs::copy(src, &dest).map_err(|e| format!("Failed to copy font: {e}"))?;
    }
    let family = read_font_family_from_path(&dest).unwrap_or_else(|| {
        dest.file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("CustomFont")
            .to_string()
    });
    let web_url = media_server.font_url(&safe_name);
    Ok(FontOption {
        label: format!("{family} (Custom)"),
        family,
        source: "custom".to_string(),
        file_path: Some(dest.to_string_lossy().to_string()),
        web_url: Some(web_url),
    })
}

fn system_font_dirs() -> Vec<PathBuf> {
    let mut dirs_out = Vec::new();
    #[cfg(target_os = "windows")]
    {
        if let Some(windir) = std::env::var_os("WINDIR") {
            dirs_out.push(PathBuf::from(windir).join("Fonts"));
        } else {
            dirs_out.push(PathBuf::from(r"C:\Windows\Fonts"));
        }
        if let Some(local) = dirs::data_local_dir() {
            dirs_out.push(local.join("Microsoft").join("Windows").join("Fonts"));
        }
    }
    #[cfg(target_os = "macos")]
    {
        dirs_out.push(PathBuf::from("/Library/Fonts"));
        dirs_out.push(PathBuf::from("/System/Library/Fonts"));
        if let Some(home) = dirs::home_dir() {
            dirs_out.push(home.join("Library").join("Fonts"));
        }
    }
    #[cfg(target_os = "linux")]
    {
        dirs_out.push(PathBuf::from("/usr/share/fonts"));
        dirs_out.push(PathBuf::from("/usr/local/share/fonts"));
        if let Some(home) = dirs::home_dir() {
            dirs_out.push(home.join(".local").join("share").join("fonts"));
            dirs_out.push(home.join(".fonts"));
        }
    }
    dirs_out
}

fn collect_font_files(dir: &Path, depth: usize, out: &mut Vec<PathBuf>) {
    if depth == 0 || !dir.is_dir() {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let p = entry.path();
        if p.is_dir() {
            collect_font_files(&p, depth - 1, out);
        } else if let Some(ext) = p.extension().and_then(|s| s.to_str()) {
            let low = ext.to_ascii_lowercase();
            if low == "ttf" || low == "otf" {
                out.push(p);
            }
        }
    }
}

pub fn list_available_fonts(media_server: &MediaServer) -> Vec<FontOption> {
    let mut results = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();

    // 1. Custom imported fonts in fonts_dir()
    let cdir = fonts_dir();
    let mut custom_files = Vec::new();
    collect_font_files(&cdir, 1, &mut custom_files);
    custom_files.sort();
    for path in custom_files {
        let Some(fname) = path.file_name().and_then(|s| s.to_str()) else {
            continue;
        };
        let family = read_font_family_from_path(&path).unwrap_or_else(|| {
            path.file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("CustomFont")
                .to_string()
        });
        let key = family.to_ascii_lowercase();
        if seen.insert(key) {
            results.push(FontOption {
                label: format!("{family} (Custom)"),
                family,
                source: "custom".to_string(),
                file_path: Some(path.to_string_lossy().to_string()),
                web_url: Some(media_server.font_url(fname)),
            });
        }
    }

    // 2. Priority Arabic-friendly & popular system fonts
    let priority = [
        "Segoe UI",
        "Tahoma",
        "Arial",
        "Cairo",
        "Tajawal",
        "Amiri",
        "IBM Plex Sans Arabic",
        "Noto Sans Arabic",
        "Noto Kufi Arabic",
        "Almarai",
        "Sakkal Majalla",
        "Simplified Arabic",
        "Arabic Typesetting",
        "Traditional Arabic",
        "Calibri",
        "Verdana",
        "Georgia",
        "Roboto",
        "Inter",
    ];
    let mut sys_files = Vec::new();
    for d in system_font_dirs() {
        collect_font_files(&d, 3, &mut sys_files);
    }
    let mut discovered: Vec<String> = Vec::new();
    let mut disc_seen: HashSet<String> = HashSet::new();
    for f in sys_files {
        if let Some(fam) = read_font_family_from_path(&f) {
            let trimmed = fam.trim().to_string();
            if trimmed.is_empty()
                || trimmed.starts_with('@')
                || trimmed.contains("Symbol")
                || trimmed.contains("Wingdings")
                || trimmed.contains("Webdings")
                || trimmed.contains("Marlett")
            {
                continue;
            }
            let k = trimmed.to_ascii_lowercase();
            if disc_seen.insert(k) {
                discovered.push(trimmed);
            }
        }
    }

    for p in priority {
        let k = p.to_ascii_lowercase();
        if disc_seen.contains(&k) && seen.insert(k) {
            results.push(FontOption {
                label: p.to_string(),
                family: p.to_string(),
                source: "system".to_string(),
                file_path: None,
                web_url: None,
            });
        }
    }

    discovered.sort_by_key(|a| a.to_ascii_lowercase());
    let mut extra = 0usize;
    for fam in discovered {
        if extra >= 60 {
            break;
        }
        let k = fam.to_ascii_lowercase();
        if seen.insert(k) {
            results.push(FontOption {
                label: fam.clone(),
                family: fam,
                source: "system".to_string(),
                file_path: None,
                web_url: None,
            });
            extra += 1;
        }
    }

    if results.is_empty() {
        results.push(FontOption {
            label: "Arial".to_string(),
            family: "Arial".to_string(),
            source: "system".to_string(),
            file_path: None,
            web_url: None,
        });
    }

    results
}

/// Converts `#RRGGBB` + `opacity` (0.0 transparent .. 1.0 opaque) into ASS `&HAABBGGRR`.
pub fn hex_to_ass_color(hex: &str, opacity: f32) -> String {
    let h = hex.trim().trim_start_matches('#');
    let (r, g, b) = if h.len() >= 6 {
        let r = u8::from_str_radix(&h[0..2], 16).unwrap_or(255);
        let g = u8::from_str_radix(&h[2..4], 16).unwrap_or(255);
        let b = u8::from_str_radix(&h[4..6], 16).unwrap_or(255);
        (r, g, b)
    } else {
        (255, 255, 255)
    };
    let op = opacity.clamp(0.0, 1.0);
    let alpha = ((1.0 - op) * 255.0).round() as u8;
    format!("&H{alpha:02X}{b:02X}{g:02X}{r:02X}")
}

/// Formats seconds as ASS timestamp `H:MM:SS.cc`.
pub fn fmt_ass_time(sec: f32) -> String {
    let cs_total = (sec.max(0.0) * 100.0).round() as u64;
    let cs = cs_total % 100;
    let s_total = cs_total / 100;
    let s = s_total % 60;
    let m_total = s_total / 60;
    let m = m_total % 60;
    let h = m_total / 60;
    format!("{h}:{m:02}:{s:02}.{cs:02}")
}

fn escape_ass_text(text: &str) -> String {
    text.replace('{', "(")
        .replace('}', ")")
        .replace("\r\n", "\\N")
        .replace('\n', "\\N")
        .replace('\r', "")
        .trim()
        .to_string()
}

/// Generates a UTF-8 BOM ASS subtitle file styled for libass + HarfBuzz Arabic shaping.
pub fn generate_ass(
    cues: &[Cue],
    mode: ExportMode,
    style: &SubtitleStyle,
    play_res_x: u32,
    play_res_y: u32,
) -> String {
    let rx = play_res_x.max(320);
    let ry = play_res_y.max(240);
    // Scale font size proportionally relative to 480p logical height so 24 looks balanced on 720p/1080p/360p.
    let scale = (ry as f32 / 480.0).clamp(0.75, 3.0);
    let font_size = ((style.font_size.clamp(12, 64) as f32) * scale).round() as u32;
    let sec_font_size = ((font_size as f32) * 0.76).round().max(12.0) as u32;
    let outline_px = (style.outline_width.clamp(0.0, 6.0) * scale * 0.65).max(0.0);
    let margin_v = ((style.margin_bottom.clamp(8, 220) as f32) * (ry as f32 / 720.0)).round() as u32;
    let margin_lr = ((rx as f32) * 0.045).round().max(16.0) as u32;

    let align = match style.alignment.as_str() {
        "top" => 8,
        "middle" => 5,
        _ => 2,
    };
    let bold_flag = if style.bold { -1 } else { 0 };
    let primary_c = hex_to_ass_color(&style.primary_color, 1.0);
    let secondary_c = hex_to_ass_color(&style.secondary_color, 1.0);
    let use_box = style.bg_opacity > 0.05;
    let border_style = if use_box { 3 } else { 1 };
    let outline_c = if use_box {
        hex_to_ass_color("#070913", style.bg_opacity.clamp(0.0, 1.0))
    } else {
        hex_to_ass_color(&style.outline_color, 1.0)
    };
    let back_c = hex_to_ass_color("#000000", style.bg_opacity.clamp(0.0, 1.0));
    let safe_font = style.font_family.replace(',', " ").trim().to_string();
    let font_name = if safe_font.is_empty() {
        "Arial".to_string()
    } else {
        safe_font
    };
    let box_pad = if use_box {
        (outline_px.max(3.5)).min(14.0)
    } else {
        outline_px
    };

    let mut out = String::with_capacity(cues.len() * 140 + 600);
    out.push('\u{FEFF}');
    out.push_str("[Script Info]\r\n");
    out.push_str("Title: TinyASR Studio Subtitles\r\n");
    out.push_str("ScriptType: v4.00+\r\n");
    out.push_str(&format!("PlayResX: {rx}\r\n"));
    out.push_str(&format!("PlayResY: {ry}\r\n"));
    out.push_str("WrapStyle: 0\r\n");
    out.push_str("ScaledBorderAndShadow: yes\r\n");
    out.push_str("YCbCr Matrix: TV.709\r\n\r\n");

    out.push_str("[V4+ Styles]\r\n");
    out.push_str("Format: Name, Fontname, Fontsize, PrimaryColour, SecondaryColour, OutlineColour, BackColour, Bold, Italic, Underline, StrikeOut, ScaleX, ScaleY, Spacing, Angle, BorderStyle, Outline, Shadow, Alignment, MarginL, MarginR, MarginV, Encoding\r\n");
    out.push_str(&format!(
        "Style: Default,{font_name},{font_size},{primary_c},{secondary_c},{outline_c},{back_c},{bold_flag},0,0,0,100,100,0,0,{border_style},{box_pad:.1},1.0,{align},{margin_lr},{margin_lr},{margin_v},1\r\n"
    ));
    out.push_str(&format!(
        "Style: Secondary,{font_name},{sec_font_size},{secondary_c},{primary_c},{outline_c},{back_c},{bold_flag},0,0,0,100,100,0,0,{border_style},{box_pad:.1},0.8,{align},{margin_lr},{margin_lr},{margin_v},1\r\n\r\n"
    ));

    out.push_str("[Events]\r\n");
    out.push_str("Format: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\r\n");

    for c in cues {
        let start = fmt_ass_time(c.start);
        let end = fmt_ass_time(c.end.max(c.start + 0.25));
        let orig = escape_ass_text(&c.text);
        let tr = c
            .translation
            .as_deref()
            .map(escape_ass_text)
            .unwrap_or_default();

        let text = match mode {
            ExportMode::Translated => {
                if !tr.is_empty() {
                    tr
                } else {
                    orig
                }
            }
            ExportMode::Bilingual => {
                if !tr.is_empty() && !orig.is_empty() {
                    format!("{tr}\\N{{\\rSecondary}}{orig}")
                } else if !tr.is_empty() {
                    tr
                } else {
                    orig
                }
            }
            ExportMode::Original => orig,
        };

        if !text.is_empty() {
            out.push_str(&format!(
                "Dialogue: 0,{start},{end},Default,,0,0,0,,{text}\r\n"
            ));
        }
    }

    out
}

pub fn escape_ffmpeg_filter_path(p: &Path) -> String {
    let s = p.to_string_lossy().replace('\\', "/");
    s.replace(':', "\\:")
        .replace('\'', "\\'")
        .replace(',', "\\,")
        .replace('[', "\\[")
        .replace(']', "\\]")
}

pub fn probe_video_info(media_path: &Path) -> (u32, u32, f64) {
    if let Some(ffprobe) = find_executable("ffprobe") {
        let mut cmd = Command::new(ffprobe);
        configure_hidden(&mut cmd);
        cmd.args([
            "-v",
            "error",
            "-select_streams",
            "v:0",
            "-show_entries",
            "stream=width,height:format=duration",
            "-of",
            "default=noprint_wrappers=1",
        ])
        .arg(media_path);
        if let Ok(out) = cmd.output() {
            let txt = String::from_utf8_lossy(&out.stdout);
            let mut w = 0u32;
            let mut h = 0u32;
            let mut dur = 0.0f64;
            for line in txt.lines() {
                if let Some(v) = line.strip_prefix("width=") {
                    w = v.trim().parse().unwrap_or(0);
                } else if let Some(v) = line.strip_prefix("height=") {
                    h = v.trim().parse().unwrap_or(0);
                } else if let Some(v) = line.strip_prefix("duration=") {
                    dur = v.trim().parse().unwrap_or(0.0);
                }
            }
            if w > 0 && h > 0 {
                return (w, h, dur);
            }
        }
    }
    (1280, 720, 0.0)
}

pub fn burn_subtitles_to_video(
    media_path: &Path,
    cues: &[Cue],
    opts: &BurnOptions,
    out_path: &Path,
    cancel: &AtomicBool,
    on_progress: impl Fn(f32, &str),
) -> Result<(), String> {
    let ffmpeg = find_executable("ffmpeg")
        .ok_or_else(|| "ffmpeg not found. Please install ffmpeg to burn subtitles.".to_string())?;
    if !media_path.is_file() {
        return Err("Source video file not found.".to_string());
    }
    if cues.is_empty() {
        return Err("No subtitles to burn.".to_string());
    }

    on_progress(2.0, "Probing video dimensions...");
    let (w, h, dur_s) = probe_video_info(media_path);
    let mode = ExportMode::from_str_lossy(&opts.variant);
    let ass_content = generate_ass(cues, mode, &opts.style, w, h);

    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let tmp_dir = std::env::temp_dir().join("tinyasr_studio_burn");
    let _ = fs::create_dir_all(&tmp_dir);
    let ass_path = tmp_dir.join(format!("burn_{ts}.ass"));
    fs::write(&ass_path, ass_content).map_err(|e| format!("Failed to write ASS file: {e}"))?;

    let fdir = fonts_dir();
    let esc_ass = escape_ffmpeg_filter_path(&ass_path);
    let esc_fonts = escape_ffmpeg_filter_path(&fdir);
    let vf = format!(
        "scale=trunc(iw/2)*2:trunc(ih/2)*2,ass=filename='{esc_ass}':fontsdir='{esc_fonts}'"
    );

    let crf = match opts.crf {
        16..=32 => opts.crf,
        _ => 21,
    };
    let preset = match opts.preset.as_str() {
        "veryfast" | "faster" | "fast" | "medium" | "slow" => opts.preset.as_str(),
        _ => "fast",
    };

    on_progress(5.0, "Burning subtitles into MP4...");
    let mut cmd = Command::new(&ffmpeg);
    configure_hidden(&mut cmd);
    cmd.args(["-y", "-i"])
        .arg(media_path)
        .args(["-vf", &vf])
        .args([
            "-c:v",
            "libx264",
            "-preset",
            preset,
            "-crf",
            &crf.to_string(),
            "-pix_fmt",
            "yuv420p",
            "-c:a",
            "aac",
            "-b:a",
            "192k",
            "-movflags",
            "+faststart",
            "-progress",
            "pipe:1",
            "-nostats",
        ])
        .arg(out_path)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    let mut child = cmd
        .spawn()
        .map_err(|e| format!("Failed to start ffmpeg: {e}"))?;

    let stderr_handle = child.stderr.take().map(|err| {
        std::thread::spawn(move || {
            let mut s = String::new();
            let mut reader = BufReader::new(err);
            let _ = reader.read_to_string(&mut s);
            s
        })
    });

    if let Some(stdout) = child.stdout.take() {
        let reader = BufReader::new(stdout);
        for line in reader.lines().flatten() {
            if cancel.load(Ordering::Relaxed) {
                let _ = child.kill();
                let _ = child.wait();
                let _ = fs::remove_file(&ass_path);
                let _ = fs::remove_file(out_path);
                return Err("Burn-in cancelled.".to_string());
            }
            if let Some(us_str) = line.strip_prefix("out_time_us=") {
                if let Ok(us) = us_str.trim().parse::<f64>() {
                    if dur_s > 0.1 {
                        let pct = ((us / 1_000_000.0) / dur_s * 94.0 + 5.0).clamp(5.0, 99.0) as f32;
                        on_progress(pct, &format!("Encoding MP4... {:.0}%", pct));
                    }
                }
            }
        }
    }

    let status = child
        .wait()
        .map_err(|e| format!("Failed waiting for ffmpeg: {e}"))?;
    let stderr_txt = stderr_handle
        .and_then(|h| h.join().ok())
        .unwrap_or_default();
    let _ = fs::remove_file(&ass_path);

    if cancel.load(Ordering::Relaxed) {
        let _ = fs::remove_file(out_path);
        return Err("Burn-in cancelled.".to_string());
    }
    if !status.success() {
        let tail: Vec<&str> = stderr_txt.lines().rev().take(8).collect();
        let tail_msg = tail.into_iter().rev().collect::<Vec<_>>().join(" | ");
        return Err(format!("ffmpeg burn-in failed: {tail_msg}"));
    }

    on_progress(100.0, "Burn-in complete.");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_hex_to_ass_color() {
        assert_eq!(hex_to_ass_color("#FFFFFF", 1.0), "&H00FFFFFF");
        assert_eq!(hex_to_ass_color("#38BDF8", 1.0), "&H00F8BD38");
        assert_eq!(hex_to_ass_color("#000000", 0.0), "&HFF000000");
        assert_eq!(hex_to_ass_color("#000000", 0.5), "&H80000000");
    }

    #[test]
    fn test_fmt_ass_time() {
        assert_eq!(fmt_ass_time(0.0), "0:00:00.00");
        assert_eq!(fmt_ass_time(65.43), "0:01:05.43");
        assert_eq!(fmt_ass_time(3723.5), "1:02:03.50");
    }

    #[test]
    fn test_generate_ass_bilingual_and_arabic() {
        let cues = vec![Cue {
            id: 1,
            start: 1.0,
            end: 3.5,
            text: "Merhaba dünya".to_string(),
            translation: Some("مرحباً بالعالم".to_string()),
        }];
        let style = SubtitleStyle {
            font_family: "Tahoma".to_string(),
            font_size: 24,
            bold: true,
            primary_color: "#FFFFFF".to_string(),
            secondary_color: "#FDE68A".to_string(),
            bg_opacity: 0.6,
            ..Default::default()
        };
        let ass = generate_ass(&cues, ExportMode::Bilingual, &style, 1280, 720);
        assert!(ass.starts_with('\u{FEFF}'));
        assert!(ass.contains("PlayResX: 1280"));
        assert!(ass.contains("Style: Default,Tahoma,"));
        assert!(ass.contains("مرحباً بالعالم\\N{\\rSecondary}Merhaba dünya"));
    }

    #[test]
    fn test_escape_ffmpeg_filter_path() {
        let p = Path::new(r"C:\Users\me\burn_123.ass");
        assert_eq!(
            escape_ffmpeg_filter_path(p),
            r"C\:/Users/me/burn_123.ass"
        );
    }
}

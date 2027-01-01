use std::fs;
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::thread;

#[cfg(target_os = "windows")]
use std::os::windows::process::CommandExt;

#[cfg(target_os = "windows")]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

pub fn configure_hidden(cmd: &mut Command) {
    #[cfg(target_os = "windows")]
    {
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = cmd;
    }
}

pub fn find_executable(name: &str) -> Option<PathBuf> {
    #[cfg(target_os = "windows")]
    let exe_name = if name.to_ascii_lowercase().ends_with(".exe") {
        name.to_string()
    } else {
        format!("{name}.exe")
    };
    #[cfg(not(target_os = "windows"))]
    let exe_name = name.to_string();

    if let Some(paths) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&paths) {
            let cand = dir.join(&exe_name);
            if cand.is_file() {
                return Some(cand);
            }
        }
    }

    if let Some(home) = dirs::home_dir() {
        for rel in [".local/bin", "bin", ".cargo/bin"] {
            let cand = home.join(rel).join(&exe_name);
            if cand.is_file() {
                return Some(cand);
            }
        }
    }

    #[cfg(target_os = "macos")]
    {
        for dir in ["/opt/homebrew/bin", "/usr/local/bin"] {
            let cand = Path::new(dir).join(&exe_name);
            if cand.is_file() {
                return Some(cand);
            }
        }
    }

    #[cfg(target_os = "linux")]
    {
        for dir in ["/usr/bin", "/usr/local/bin", "/snap/bin"] {
            let cand = Path::new(dir).join(&exe_name);
            if cand.is_file() {
                return Some(cand);
            }
        }
    }

    #[cfg(target_os = "windows")]
    {
        if exe_name.eq_ignore_ascii_case("SubtitleEdit.exe") {
            let candidates = [
                PathBuf::from(r"C:\Program Files\Subtitle Edit\SubtitleEdit.exe"),
                PathBuf::from(r"C:\Program Files (x86)\Subtitle Edit\SubtitleEdit.exe"),
            ];
            for c in candidates {
                if c.is_file() {
                    return Some(c);
                }
            }
            if let Some(local_app) = dirs::data_local_dir() {
                let c = local_app
                    .join("Programs")
                    .join("Subtitle Edit")
                    .join("SubtitleEdit.exe");
                if c.is_file() {
                    return Some(c);
                }
            }
        }

        if exe_name.eq_ignore_ascii_case("ffmpeg.exe") {
            if let Some(local_app) = dirs::data_local_dir() {
                let winget_pkgs = local_app
                    .join("Microsoft")
                    .join("WinGet")
                    .join("Packages");
                if let Ok(entries) = fs::read_dir(&winget_pkgs) {
                    for entry in entries.flatten() {
                        let p = entry.path();
                        if p.file_name()
                            .and_then(|s| s.to_str())
                            .is_some_and(|s| s.to_ascii_lowercase().contains("ffmpeg"))
                        {
                            if let Some(found) = find_file_recursive(&p, "ffmpeg.exe", 3) {
                                return Some(found);
                            }
                        }
                    }
                }
            }
        }
    }

    None
}

#[cfg(target_os = "windows")]
fn find_file_recursive(dir: &Path, target: &str, depth: usize) -> Option<PathBuf> {
    if depth == 0 {
        return None;
    }
    let entries = fs::read_dir(dir).ok()?;
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_file()
            && path
                .file_name()
                .and_then(|s| s.to_str())
                .is_some_and(|s| s.eq_ignore_ascii_case(target))
        {
            return Some(path);
        }
        if path.is_dir() {
            if let Some(found) = find_file_recursive(&path, target, depth - 1) {
                return Some(found);
            }
        }
    }
    None
}

fn parse_percent(line: &str) -> Option<f32> {
    let idx = line.find("[download]")?;
    let rest = &line[idx + "[download]".len()..];
    let pct_pos = rest.find('%')?;
    let num_str = rest[..pct_pos].split_whitespace().last()?;
    num_str.parse::<f32>().ok()
}

pub fn download_media_from_url(
    url: &str,
    temp_dir: &Path,
    keep_video: bool,
    cancel: &AtomicBool,
    on_progress: &dyn Fn(f32, &str),
) -> Result<(PathBuf, String), String> {
    let ytdlp = find_executable("yt-dlp")
        .ok_or_else(|| "yt-dlp not found. Install it to transcribe from URLs.".to_string())?;
    let has_node = find_executable("node").is_some();

    fs::create_dir_all(temp_dir).map_err(|e| format!("Failed to create temp dir: {e}"))?;
    if let Ok(entries) = fs::read_dir(temp_dir) {
        for entry in entries.flatten() {
            let p = entry.path();
            if p.file_name()
                .and_then(|s| s.to_str())
                .is_some_and(|s| s.starts_with("downloaded."))
            {
                let _ = fs::remove_file(p);
            }
        }
    }

    let out_tmpl = temp_dir.join("downloaded.%(ext)s");
    let mut cmd = Command::new(&ytdlp);
    configure_hidden(&mut cmd);
    if has_node {
        cmd.args(["--js-runtimes", "node"]);
    }
    cmd.arg("--no-playlist");
    if keep_video {
        cmd.args([
            "-f",
            "bv*[height<=720][ext=mp4]+ba[ext=m4a]/bv*[height<=720]+ba/b[ext=mp4]/b",
            "--merge-output-format",
            "mp4",
        ]);
    } else {
        cmd.args(["-f", "bestaudio/best"]);
    }
    cmd.args([
        "--newline",
        "--no-warnings",
        "--print",
        "before_dl:TITLE:%(title)s",
        "-o",
        out_tmpl.to_str().unwrap_or("downloaded.%(ext)s"),
        url,
    ]);
    cmd.stdout(Stdio::piped()).stderr(Stdio::piped());

    on_progress(5.0, "Fetching media info from URL...");

    let mut child = cmd
        .spawn()
        .map_err(|e| format!("Failed to launch yt-dlp: {e}"))?;

    let stdout = child.stdout.take();
    let stderr = child.stderr.take();
    let (tx, rx) = mpsc::channel::<String>();

    if let Some(out) = stdout {
        let txc = tx.clone();
        thread::spawn(move || {
            for line in BufReader::new(out).lines().map_while(Result::ok) {
                let _ = txc.send(line);
            }
        });
    }
    if let Some(err) = stderr {
        let txc = tx.clone();
        thread::spawn(move || {
            for line in BufReader::new(err).lines().map_while(Result::ok) {
                let _ = txc.send(line);
            }
        });
    }
    drop(tx);

    let mut title = String::from("video");
    let mut last_err_line = String::new();

    loop {
        if cancel.load(Ordering::Relaxed) {
            let _ = child.kill();
            let _ = child.wait();
            return Err("Cancelled.".to_string());
        }
        match rx.recv_timeout(std::time::Duration::from_millis(120)) {
            Ok(line) => {
                if let Some(t) = line.strip_prefix("TITLE:") {
                    let t_clean = t.trim();
                    if !t_clean.is_empty() {
                        title = t_clean.to_string();
                        on_progress(10.0, &format!("Downloading audio: {title}"));
                    }
                } else if let Some(pct) = parse_percent(&line) {
                    on_progress(
                        10.0 + pct * 0.85,
                        &format!("Downloading audio ({pct:.0}%): {title}"),
                    );
                } else if line.to_ascii_lowercase().contains("error:") {
                    last_err_line = line;
                }
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {
                if let Ok(Some(_)) = child.try_wait() {
                    while let Ok(line) = rx.try_recv() {
                        if let Some(t) = line.strip_prefix("TITLE:") {
                            let tc = t.trim();
                            if !tc.is_empty() {
                                title = tc.to_string();
                            }
                        } else if line.to_ascii_lowercase().contains("error:") {
                            last_err_line = line;
                        }
                    }
                    break;
                }
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        }
    }

    let status = child
        .wait()
        .map_err(|e| format!("Failed waiting for yt-dlp: {e}"))?;
    if !status.success() {
        let msg = if last_err_line.is_empty() {
            format!("URL download failed (exit {status})")
        } else {
            format!("URL download failed: {last_err_line}")
        };
        return Err(msg);
    }

    let downloaded = fs::read_dir(temp_dir)
        .map_err(|e| format!("Failed to read temp dir: {e}"))?
        .flatten()
        .map(|e| e.path())
        .find(|p| {
            p.is_file()
                && p.file_name()
                    .and_then(|s| s.to_str())
                    .is_some_and(|s| s.starts_with("downloaded.") && !s.ends_with(".part"))
        })
        .ok_or_else(|| "Downloaded audio file not found.".to_string())?;

    on_progress(100.0, &format!("Downloaded: {title}"));
    Ok((downloaded, title))
}

pub fn extract_pcm_f32_16k(
    input_path: &Path,
    cancel: &AtomicBool,
) -> Result<(Vec<f32>, f64), String> {
    let ffmpeg = find_executable("ffmpeg")
        .ok_or_else(|| "ffmpeg not found. Install ffmpeg to decode audio/video files.".to_string())?;

    let mut cmd = Command::new(&ffmpeg);
    configure_hidden(&mut cmd);
    cmd.args(["-y", "-v", "error", "-i"])
        .arg(input_path)
        .args(["-ac", "1", "-ar", "16000", "-f", "f32le", "pipe:1"])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    let mut child = cmd
        .spawn()
        .map_err(|e| format!("Failed to launch ffmpeg: {e}"))?;

    let mut stdout = child
        .stdout
        .take()
        .ok_or_else(|| "Failed to capture ffmpeg stdout.".to_string())?;
    let mut stderr = child.stderr.take();
    let stderr_handle = thread::spawn(move || {
        let mut s = String::new();
        if let Some(ref mut err) = stderr {
            let _ = err.read_to_string(&mut s);
        }
        s
    });

    let mut samples: Vec<f32> = Vec::with_capacity(16_000 * 60);
    let mut buf = vec![0u8; 64 * 1024];
    let mut leftover: Vec<u8> = Vec::with_capacity(4);

    loop {
        if cancel.load(Ordering::Relaxed) {
            let _ = child.kill();
            let _ = child.wait();
            return Err("Cancelled.".to_string());
        }
        let n = stdout
            .read(&mut buf)
            .map_err(|e| format!("Failed reading audio from ffmpeg: {e}"))?;
        if n == 0 {
            break;
        }
        let mut slice = &buf[..n];
        if !leftover.is_empty() {
            while leftover.len() < 4 && !slice.is_empty() {
                leftover.push(slice[0]);
                slice = &slice[1..];
            }
            if leftover.len() == 4 {
                samples.push(f32::from_le_bytes([
                    leftover[0],
                    leftover[1],
                    leftover[2],
                    leftover[3],
                ]));
                leftover.clear();
            }
        }
        let chunks = slice.chunks_exact(4);
        leftover.extend_from_slice(chunks.remainder());
        for b in chunks {
            samples.push(f32::from_le_bytes([b[0], b[1], b[2], b[3]]));
        }
    }

    let status = child
        .wait()
        .map_err(|e| format!("Failed waiting for ffmpeg: {e}"))?;
    let err_text = stderr_handle.join().unwrap_or_default();
    if !status.success() {
        let detail = err_text.trim();
        return Err(if detail.is_empty() {
            format!("ffmpeg failed ({status})")
        } else {
            format!("ffmpeg failed: {detail}")
        });
    }

    if samples.is_empty() {
        return Err("No audio stream found in input media.".to_string());
    }

    let duration_s = samples.len() as f64 / tinyasr::SAMPLE_RATE as f64;
    Ok((samples, duration_s))
}

pub fn sanitize_filename(name: &str) -> String {
    let mut out: String = name
        .chars()
        .map(|c| match c {
            '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '_',
            c if c.is_control() => ' ',
            c => c,
        })
        .collect();
    out = out.trim().trim_matches('.').to_string();
    if out.len() > 80 {
        out = out.chars().take(80).collect();
    }
    if out.is_empty() {
        "transcript".to_string()
    } else {
        out
    }
}

pub fn open_in_file_manager(path: &Path) {
    #[cfg(target_os = "windows")]
    {
        let _ = Command::new("explorer.exe").arg(path).spawn();
    }
    #[cfg(target_os = "macos")]
    {
        let _ = Command::new("open").arg(path).spawn();
    }
    #[cfg(target_os = "linux")]
    {
        let _ = Command::new("xdg-open").arg(path).spawn();
    }
}

pub fn open_with_default_app(path: &Path) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        Command::new("cmd")
            .args(["/C", "start", ""])
            .arg(path)
            .spawn()
            .map_err(|e| format!("Failed to open file: {e}"))?;
        Ok(())
    }
    #[cfg(target_os = "macos")]
    {
        Command::new("open")
            .arg(path)
            .spawn()
            .map_err(|e| format!("Failed to open file: {e}"))?;
        Ok(())
    }
    #[cfg(target_os = "linux")]
    {
        Command::new("xdg-open")
            .arg(path)
            .spawn()
            .map_err(|e| format!("Failed to open file: {e}"))?;
        Ok(())
    }
}

use std::collections::HashSet;
use std::ffi::OsString;
use std::fs;
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::thread;

#[cfg(target_os = "windows")]
use std::os::windows::fs::MetadataExt;
#[cfg(target_os = "windows")]
use std::os::windows::process::CommandExt;

#[cfg(target_os = "windows")]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[cfg(target_os = "windows")]
fn strip_verbatim_prefix(p: &Path) -> PathBuf {
    let s = p.to_string_lossy();
    if let Some(rest) = s.strip_prefix(r"\\?\") {
        if !rest.to_ascii_uppercase().starts_with(r"UNC\") {
            return PathBuf::from(rest);
        }
    }
    p.to_path_buf()
}

/// Builds a sanitized PATH for child processes on Windows that excludes unreadable,
/// nonexistent, or unresolvable reparse-point/junction directories (preventing
/// Python/yt-dlp `[WinError 448]` untrusted mount point failures under RedirectionGuard).
fn sanitized_child_path(priority_exes: &[&Path]) -> Option<OsString> {
    #[cfg(not(target_os = "windows"))]
    {
        let _ = priority_exes;
        None
    }
    #[cfg(target_os = "windows")]
    {
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;

        let mut dirs_out: Vec<PathBuf> = Vec::new();
        let mut seen: HashSet<String> = HashSet::new();

        let push_safe = |dir: &Path, dirs_out: &mut Vec<PathBuf>, seen: &mut HashSet<String>| {
            let clean = strip_verbatim_prefix(dir);
            if clean.as_os_str().is_empty() || fs::read_dir(&clean).is_err() {
                return;
            }
            let chosen = if let Ok(canon) = fs::canonicalize(&clean) {
                let real = strip_verbatim_prefix(&canon);
                if fs::read_dir(&real).is_err() {
                    return;
                }
                real
            } else {
                let Ok(meta) = fs::symlink_metadata(&clean) else {
                    return;
                };
                if (meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT) != 0 {
                    return;
                }
                clean
            };
            let key = chosen.to_string_lossy().to_ascii_lowercase();
            if seen.insert(key) {
                dirs_out.push(chosen);
            }
        };

        for exe in priority_exes {
            if let Some(parent) = exe.parent() {
                push_safe(parent, &mut dirs_out, &mut seen);
            }
        }
        if let Some(paths) = std::env::var_os("PATH") {
            for dir in std::env::split_paths(&paths) {
                push_safe(&dir, &mut dirs_out, &mut seen);
            }
        }

        if dirs_out.is_empty() {
            None
        } else {
            std::env::join_paths(dirs_out).ok()
        }
    }
}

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

    // 1. Prefer bundled / installer-downloaded tools inside <exe_dir>\bin\ or <exe_dir>\
    if let Ok(cur_exe) = std::env::current_exe() {
        if let Some(exe_dir) = cur_exe.parent() {
            for cand in [exe_dir.join("bin").join(&exe_name), exe_dir.join(&exe_name)] {
                if cand.is_file() {
                    return Some(cand);
                }
            }
        }
    }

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
    let node_exe = find_executable("node");
    let deno_exe = find_executable("deno");
    let ffmpeg_exe = find_executable("ffmpeg");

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

    let mut priority_exes: Vec<&Path> = vec![ytdlp.as_path()];
    if let Some(ref ff) = ffmpeg_exe {
        priority_exes.push(ff.as_path());
    }
    if let Some(ref node) = node_exe {
        priority_exes.push(node.as_path());
    }
    if let Some(ref deno) = deno_exe {
        priority_exes.push(deno.as_path());
    }
    if let Some(safe_path) = sanitized_child_path(&priority_exes) {
        cmd.env("PATH", safe_path);
    }

    if let Some(ref ff) = ffmpeg_exe {
        if let Some(ff_dir) = ff.parent() {
            cmd.arg("--ffmpeg-location").arg(ff_dir);
        }
    }
    if let Some(ref node) = node_exe {
        cmd.args(["--js-runtimes", &format!("node:{}", node.display())]);
    } else if let Some(ref deno) = deno_exe {
        cmd.args(["--js-runtimes", &format!("deno:{}", deno.display())]);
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

    let media_kind = if keep_video { "video" } else { "audio" };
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
                        on_progress(10.0, &format!("Downloading {media_kind}: {title}"));
                    }
                } else if let Some(pct) = parse_percent(&line) {
                    on_progress(
                        10.0 + pct * 0.85,
                        &format!("Downloading {media_kind} ({pct:.0}%): {title}"),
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
    if let Some(safe_path) = sanitized_child_path(&[ffmpeg.as_path()]) {
        cmd.env("PATH", safe_path);
    }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_sanitized_child_path_filters_nonexistent_and_keeps_valid() {
        let temp_dir = std::env::temp_dir();
        let fake_exe = temp_dir.join("tinyasr_fake_tool.exe");
        let res = sanitized_child_path(&[fake_exe.as_path()]);

        #[cfg(target_os = "windows")]
        {
            const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;
            let joined = res.expect("expected sanitized PATH on Windows");
            let entries: Vec<PathBuf> = std::env::split_paths(&joined).collect();
            assert!(!entries.is_empty(), "sanitized PATH should not be empty");

            let expected_parent = strip_verbatim_prefix(
                &fs::canonicalize(&temp_dir).unwrap_or_else(|_| temp_dir.clone()),
            )
            .to_string_lossy()
            .to_ascii_lowercase();
            assert!(
                entries
                    .iter()
                    .any(|p| p.to_string_lossy().to_ascii_lowercase() == expected_parent),
                "expected temp dir parent in sanitized PATH"
            );

            for p in &entries {
                let s = p.to_string_lossy();
                assert!(
                    !s.starts_with(r"\\?\") || s.to_ascii_uppercase().starts_with(r"\\?\UNC\"),
                    "verbatim prefix should be stripped: {s}"
                );
                assert!(
                    fs::read_dir(p).is_ok(),
                    "sanitized entry must be readable: {s}"
                );
                if let Ok(meta) = fs::symlink_metadata(p) {
                    assert_eq!(
                        meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT,
                        0,
                        "reparse point should be resolved or dropped: {s}"
                    );
                }
            }

            let missing_exe = temp_dir
                .join("definitely_does_not_exist_tinyasr_dir_12345")
                .join("missing.exe");
            let res_missing = sanitized_child_path(&[missing_exe.as_path()])
                .expect("expected sanitized PATH");
            let missing_entries: Vec<PathBuf> = std::env::split_paths(&res_missing).collect();
            assert!(
                !missing_entries
                    .iter()
                    .any(|p| p.to_string_lossy().contains("definitely_does_not_exist_tinyasr_dir_12345")),
                "nonexistent directory must be filtered out"
            );
        }

        #[cfg(not(target_os = "windows"))]
        {
            assert!(res.is_none());
        }
    }
}

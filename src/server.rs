use std::fs::File;
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;

/// Lightweight local HTTP server (loopback only) with RFC 7233 Byte-Range support
/// so the embedded WebView2/WebKit <video> player can stream and seek large files instantaneously.
pub struct MediaServer {
    port: u16,
    next_id: AtomicU64,
    active_file: Arc<Mutex<Option<(u64, PathBuf)>>>,
}

impl MediaServer {
    pub fn start() -> Result<Self, String> {
        let listener = TcpListener::bind("127.0.0.1:0")
            .map_err(|e| format!("Failed to bind local media server: {e}"))?;
        let port = listener
            .local_addr()
            .map_err(|e| format!("Failed to read media server port: {e}"))?
            .port();
        let active_file: Arc<Mutex<Option<(u64, PathBuf)>>> = Arc::new(Mutex::new(None));
        let active_bg = active_file.clone();

        thread::spawn(move || {
            for incoming in listener.incoming() {
                let Ok(stream) = incoming else { continue };
                let active_c = active_bg.clone();
                thread::spawn(move || {
                    let _ = handle_connection(stream, active_c);
                });
            }
        });

        Ok(Self {
            port,
            next_id: AtomicU64::new(1),
            active_file,
        })
    }

    pub fn set_media(&self, path: PathBuf) -> String {
        let id = self.next_id.fetch_add(1, Ordering::SeqCst);
        if let Ok(mut guard) = self.active_file.lock() {
            *guard = Some((id, path));
        }
        format!("http://127.0.0.1:{}/media/{id}", self.port)
    }

    pub fn font_url(&self, filename: &str) -> String {
        format!("http://127.0.0.1:{}/font/{filename}", self.port)
    }
}

pub fn is_audio_only(path: &Path) -> bool {
    matches!(
        path.extension()
            .and_then(|s| s.to_str())
            .map(|s| s.to_ascii_lowercase())
            .as_deref(),
        Some("mp3" | "wav" | "m4a" | "ogg" | "opus" | "flac" | "aac")
    )
}

fn mime_type(path: &Path) -> &'static str {
    match path
        .extension()
        .and_then(|s| s.to_str())
        .map(|s| s.to_ascii_lowercase())
        .as_deref()
    {
        Some("mp4" | "m4v") => "video/mp4",
        Some("webm") => "video/webm",
        Some("mkv") => "video/x-matroska",
        Some("mov") => "video/quicktime",
        Some("avi") => "video/x-msvideo",
        Some("ts") => "video/mp2t",
        Some("mp3") => "audio/mpeg",
        Some("wav") => "audio/wav",
        Some("m4a") => "audio/mp4",
        Some("ogg" | "opus") => "audio/ogg",
        Some("flac") => "audio/flac",
        Some("aac") => "audio/aac",
        _ => "application/octet-stream",
    }
}

fn parse_range(header_val: &str, total: u64) -> Option<(u64, u64)> {
    let spec = header_val.trim().strip_prefix("bytes=")?;
    let (s_str, e_str) = spec.split_once('-')?;
    if total == 0 {
        return None;
    }
    if s_str.is_empty() {
        let suffix: u64 = e_str.trim().parse().ok()?;
        let start = total.saturating_sub(suffix);
        return Some((start, total - 1));
    }
    let start: u64 = s_str.trim().parse().ok()?;
    if start >= total {
        return None;
    }
    let end = if e_str.trim().is_empty() {
        total - 1
    } else {
        e_str.trim().parse::<u64>().ok()?.min(total - 1)
    };
    if end < start {
        return None;
    }
    Some((start, end))
}

fn handle_connection(
    mut stream: TcpStream,
    active_file: Arc<Mutex<Option<(u64, PathBuf)>>>,
) -> std::io::Result<()> {
    let _ = stream.set_nodelay(true);
    let mut reader = BufReader::new(stream.try_clone()?);

    let mut request_line = String::new();
    if reader.read_line(&mut request_line)? == 0 {
        return Ok(());
    }
    let mut parts = request_line.split_whitespace();
    let method = parts.next().unwrap_or("");
    let path_req = parts.next().unwrap_or("");

    let mut range_header: Option<String> = None;
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line)? == 0 {
            break;
        }
        let trimmed = line.trim_end_matches(['\r', '\n']);
        if trimmed.is_empty() {
            break;
        }
        if let Some((k, v)) = trimmed.split_once(':') {
            if k.trim().eq_ignore_ascii_case("range") {
                range_header = Some(v.trim().to_string());
            }
        }
    }

    if method != "GET" && method != "HEAD" {
        let resp = "HTTP/1.1 405 Method Not Allowed\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
        let _ = stream.write_all(resp.as_bytes());
        return Ok(());
    }

    let clean_path = path_req.split('?').next().unwrap_or("");
    if let Some(font_name) = clean_path.strip_prefix("/font/") {
        if font_name.is_empty()
            || font_name.contains("..")
            || font_name.contains('/')
            || font_name.contains('\\')
        {
            let resp = "HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
            let _ = stream.write_all(resp.as_bytes());
            return Ok(());
        }
        let fp = crate::config::fonts_dir().join(font_name);
        let Ok(bytes) = std::fs::read(&fp) else {
            let resp = "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
            let _ = stream.write_all(resp.as_bytes());
            return Ok(());
        };
        let fmime = match fp
            .extension()
            .and_then(|s| s.to_str())
            .map(|s| s.to_ascii_lowercase())
            .as_deref()
        {
            Some("otf") => "font/otf",
            Some("woff2") => "font/woff2",
            _ => "font/ttf",
        };
        let headers = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: {fmime}\r\nContent-Length: {}\r\nAccess-Control-Allow-Origin: *\r\nCache-Control: public, max-age=3600\r\nConnection: close\r\n\r\n",
            bytes.len()
        );
        stream.write_all(headers.as_bytes())?;
        if method != "HEAD" {
            stream.write_all(&bytes)?;
        }
        return Ok(());
    }

    let req_id: Option<u64> = clean_path
        .strip_prefix("/media/")
        .and_then(|s| s.parse().ok());

    let file_path = active_file.lock().ok().and_then(|g| {
        let (id, p) = g.as_ref()?;
        if req_id == Some(*id) {
            Some(p.clone())
        } else {
            None
        }
    });

    let Some(file_path) = file_path else {
        let resp = "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
        let _ = stream.write_all(resp.as_bytes());
        return Ok(());
    };

    let Ok(mut file) = File::open(&file_path) else {
        let resp = "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
        let _ = stream.write_all(resp.as_bytes());
        return Ok(());
    };

    let total = file.metadata()?.len();
    let mime = mime_type(&file_path);

    let (status_line, start, end, content_range_hdr) = if let Some(ref rh) = range_header {
        if let Some((s, e)) = parse_range(rh, total) {
            (
                "HTTP/1.1 206 Partial Content",
                s,
                e,
                format!("Content-Range: bytes {s}-{e}/{total}\r\n"),
            )
        } else {
            let resp = format!(
                "HTTP/1.1 416 Range Not Satisfiable\r\nContent-Range: bytes */{total}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
            );
            let _ = stream.write_all(resp.as_bytes());
            return Ok(());
        }
    } else {
        ("HTTP/1.1 200 OK", 0, total.saturating_sub(1), String::new())
    };

    let length = if total == 0 { 0 } else { end - start + 1 };
    let headers = format!(
        "{status_line}\r\n\
         Content-Type: {mime}\r\n\
         Accept-Ranges: bytes\r\n\
         {content_range_hdr}\
         Content-Length: {length}\r\n\
         Access-Control-Allow-Origin: *\r\n\
         Cache-Control: no-store\r\n\
         Connection: close\r\n\r\n"
    );
    stream.write_all(headers.as_bytes())?;

    if method == "HEAD" || length == 0 {
        return Ok(());
    }

    file.seek(SeekFrom::Start(start))?;
    let mut remaining = length;
    let mut buf = vec![0u8; 64 * 1024];
    while remaining > 0 {
        let to_read = (remaining as usize).min(buf.len());
        let n = file.read(&mut buf[..to_read])?;
        if n == 0 {
            break;
        }
        if stream.write_all(&buf[..n]).is_err() {
            // Client aborted range request (normal during video seeking)
            break;
        }
        remaining -= n as u64;
    }
    Ok(())
}

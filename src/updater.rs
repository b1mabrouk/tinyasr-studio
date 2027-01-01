use serde::{Deserialize, Serialize};
use std::cmp::Ordering;
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering as AtomicOrdering};
use std::time::{Duration, Instant};

pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");
const REPO: &str = "b1mabrouk/tinyasr-studio";
const LATEST_WEB_URL: &str = "https://github.com/b1mabrouk/tinyasr-studio/releases/latest";
const MIN_ASSET_BYTES: u64 = 1_000_000;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct UpdateInfo {
    pub tag_name: String,
    pub version: String,
    pub asset_name: String,
    pub download_url: String,
    pub release_url: String,
    pub size_bytes: u64,
    pub release_notes: String,
    pub can_auto_install: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct UpdateCheckReport {
    pub local_version: String,
    pub latest_tag: Option<String>,
    pub update_available: bool,
    pub info: Option<UpdateInfo>,
}

pub fn platform_asset() -> (&'static str, bool) {
    #[cfg(target_os = "windows")]
    {
        ("TinyASR-Studio-Setup-x64.exe", true)
    }
    #[cfg(target_os = "macos")]
    {
        ("tinyasr-studio-macos-arm64.tar.gz", false)
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        ("tinyasr-studio-linux-x64.tar.gz", false)
    }
}

pub fn compare_semver(remote: &str, local: &str) -> Ordering {
    fn parse(v: &str) -> Vec<u64> {
        let trimmed = v.trim();
        let no_v = trimmed
            .strip_prefix('v')
            .or_else(|| trimmed.strip_prefix('V'))
            .unwrap_or(trimmed);
        let core = no_v
            .split(&['-', '+'][..])
            .next()
            .unwrap_or(no_v);
        core.split('.')
            .map(|seg| seg.parse::<u64>().unwrap_or(0))
            .collect()
    }
    let r = parse(remote);
    let l = parse(local);
    let len = r.len().max(l.len());
    for i in 0..len {
        let rv = *r.get(i).unwrap_or(&0);
        let lv = *l.get(i).unwrap_or(&0);
        match rv.cmp(&lv) {
            Ordering::Equal => continue,
            ord => return ord,
        }
    }
    Ordering::Equal
}

pub fn extract_tag_from_location(loc: &str) -> Option<String> {
    let marker = "/releases/tag/";
    let idx = loc.find(marker)?;
    let rest = &loc[idx + marker.len()..];
    let tag = rest
        .split(&['/', '?', '#'][..])
        .next()
        .unwrap_or("")
        .trim();
    if tag.is_empty() {
        None
    } else {
        Some(tag.to_string())
    }
}

pub fn cleanup_old_updates() {
    let dir = std::env::temp_dir().join("tinyasr_studio_updates");
    if let Ok(entries) = fs::read_dir(&dir) {
        for entry in entries.flatten() {
            let _ = fs::remove_file(entry.path());
        }
    }
}

fn resolve_absolute_url(base: &str, loc: &str) -> String {
    if loc.starts_with("http://") || loc.starts_with("https://") {
        return loc.to_string();
    }
    if loc.starts_with('/') {
        if let Some(scheme_end) = base.find("://") {
            let after_scheme = &base[scheme_end + 3..];
            let host_end = after_scheme
                .find('/')
                .map(|i| scheme_end + 3 + i)
                .unwrap_or(base.len());
            return format!("{}{}", &base[..host_end], loc);
        }
    }
    loc.to_string()
}

pub fn resolve_latest_tag(ua: &str) -> Result<String, String> {
    let agent = ureq::AgentBuilder::new()
        .redirects(0)
        .timeout(Duration::from_secs(10))
        .build();
    let mut current = LATEST_WEB_URL.to_string();
    for _ in 0..6 {
        let resp = agent
            .get(&current)
            .set("User-Agent", ua)
            .call()
            .map_err(|e| format!("Failed to reach GitHub: {e}"))?;
        let status = resp.status();
        if matches!(status, 301 | 302 | 303 | 307 | 308) {
            let loc = resp
                .header("Location")
                .ok_or_else(|| "GitHub redirect missing Location header.".to_string())?;
            let next = resolve_absolute_url(&current, loc);
            if let Some(tag) = extract_tag_from_location(&next) {
                return Ok(tag);
            }
            current = next;
            continue;
        }
        if let Some(tag) = extract_tag_from_location(&current) {
            return Ok(tag);
        }
        return Err(format!("Unexpected GitHub response HTTP {status}."));
    }
    Err("Too many redirects resolving latest GitHub release.".to_string())
}

fn check_asset_ready(url: &str, ua: &str) -> Result<Option<u64>, String> {
    let agent = ureq::AgentBuilder::new()
        .redirects(6)
        .timeout(Duration::from_secs(12))
        .build();
    match agent.head(url).set("User-Agent", ua).call() {
        Ok(resp) => {
            if resp.status() != 200 {
                return Ok(None);
            }
            let len = resp
                .header("Content-Length")
                .and_then(|s| s.trim().parse::<u64>().ok())
                .unwrap_or(0);
            if len >= MIN_ASSET_BYTES {
                Ok(Some(len))
            } else {
                Ok(None)
            }
        }
        Err(ureq::Error::Status(404, _)) => Ok(None),
        Err(ureq::Error::Status(_, _)) => Ok(None),
        Err(e) => Err(format!("Failed checking update asset: {e}")),
    }
}

fn fetch_release_notes_best_effort(tag: &str, ua: &str) -> String {
    let url = format!("https://api.github.com/repos/{REPO}/releases/tags/{tag}");
    let agent = ureq::AgentBuilder::new()
        .timeout(Duration::from_secs(5))
        .build();
    let Ok(resp) = agent
        .get(&url)
        .set("User-Agent", ua)
        .set("Accept", "application/vnd.github+json")
        .call()
    else {
        return String::new();
    };
    if resp.status() != 200 {
        return String::new();
    }
    let Ok(text) = resp.into_string() else {
        return String::new();
    };
    let Ok(val) = serde_json::from_str::<serde_json::Value>(&text) else {
        return String::new();
    };
    val.get("body")
        .and_then(|b| b.as_str())
        .map(|s| s.trim().to_string())
        .unwrap_or_default()
}

pub fn check_for_update_report(local_version: &str) -> Result<UpdateCheckReport, String> {
    let ua = format!("TinyASR-Studio/{local_version}");
    let latest_tag = resolve_latest_tag(&ua)?;
    if compare_semver(&latest_tag, local_version) != Ordering::Greater {
        return Ok(UpdateCheckReport {
            local_version: local_version.to_string(),
            latest_tag: Some(latest_tag),
            update_available: false,
            info: None,
        });
    }
    let (asset_name, can_auto_install) = platform_asset();
    let download_url =
        format!("https://github.com/{REPO}/releases/download/{latest_tag}/{asset_name}");
    let Some(size_bytes) = check_asset_ready(&download_url, &ua)? else {
        return Ok(UpdateCheckReport {
            local_version: local_version.to_string(),
            latest_tag: Some(latest_tag),
            update_available: false,
            info: None,
        });
    };
    let release_notes = fetch_release_notes_best_effort(&latest_tag, &ua);
    let version = latest_tag
        .strip_prefix('v')
        .or_else(|| latest_tag.strip_prefix('V'))
        .unwrap_or(&latest_tag)
        .to_string();
    let info = UpdateInfo {
        tag_name: latest_tag.clone(),
        version,
        asset_name: asset_name.to_string(),
        download_url,
        release_url: format!("https://github.com/{REPO}/releases/tag/{latest_tag}"),
        size_bytes,
        release_notes,
        can_auto_install,
    };
    Ok(UpdateCheckReport {
        local_version: local_version.to_string(),
        latest_tag: Some(latest_tag),
        update_available: true,
        info: Some(info),
    })
}

pub fn check_for_update() -> Result<Option<UpdateInfo>, String> {
    Ok(check_for_update_report(CURRENT_VERSION)?.info)
}

pub fn is_valid_pe_magic(bytes: &[u8]) -> bool {
    bytes.len() >= 2 && bytes[0] == b'M' && bytes[1] == b'Z'
}

pub fn download_installer<F>(
    info: &UpdateInfo,
    cancel: &AtomicBool,
    mut on_progress: F,
) -> Result<PathBuf, String>
where
    F: FnMut(f32, u64, u64),
{
    let updates_dir = std::env::temp_dir().join("tinyasr_studio_updates");
    fs::create_dir_all(&updates_dir)
        .map_err(|e| format!("Failed creating update temp dir: {e}"))?;
    let safe_tag: String = info
        .tag_name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_') {
                c
            } else {
                '_'
            }
        })
        .collect();
    let final_path = updates_dir.join(format!("{safe_tag}-{}", info.asset_name));
    let part_path = updates_dir.join(format!("{safe_tag}-{}.part", info.asset_name));
    let _ = fs::remove_file(&part_path);

    let agent = ureq::AgentBuilder::new()
        .redirects(6)
        .timeout_connect(Duration::from_secs(20))
        .timeout_read(Duration::from_secs(60))
        .build();
    let ua = format!("TinyASR-Studio/{CURRENT_VERSION}");
    let resp = agent
        .get(&info.download_url)
        .set("User-Agent", &ua)
        .call()
        .map_err(|e| format!("Failed downloading update: {e}"))?;
    if resp.status() != 200 {
        return Err(format!("Update download failed (HTTP {}).", resp.status()));
    }
    let header_len = resp
        .header("Content-Length")
        .and_then(|s| s.trim().parse::<u64>().ok())
        .unwrap_or(0);
    let total = if header_len > 0 {
        header_len
    } else {
        info.size_bytes
    };

    let mut reader = resp.into_reader();
    let mut file = File::create(&part_path)
        .map_err(|e| format!("Failed creating temp installer file: {e}"))?;
    let mut buf = vec![0u8; 64 * 1024];
    let mut downloaded: u64 = 0;
    let mut last_report = Instant::now() - Duration::from_secs(1);

    loop {
        if cancel.load(AtomicOrdering::Relaxed) {
            drop(file);
            let _ = fs::remove_file(&part_path);
            return Err("Update cancelled.".to_string());
        }
        let n = reader
            .read(&mut buf)
            .map_err(|e| {
                let _ = fs::remove_file(&part_path);
                format!("Download read error: {e}")
            })?;
        if n == 0 {
            break;
        }
        file.write_all(&buf[..n]).map_err(|e| {
            let _ = fs::remove_file(&part_path);
            format!("Download write error: {e}")
        })?;
        downloaded += n as u64;
        if last_report.elapsed() >= Duration::from_millis(120) || (total > 0 && downloaded >= total)
        {
            last_report = Instant::now();
            let pct = if total > 0 {
                ((downloaded as f64 / total as f64) * 100.0).clamp(0.0, 100.0) as f32
            } else {
                0.0
            };
            on_progress(pct, downloaded, total);
        }
    }
    file.flush()
        .map_err(|e| format!("Failed flushing installer file: {e}"))?;
    drop(file);

    if downloaded < MIN_ASSET_BYTES {
        let _ = fs::remove_file(&part_path);
        return Err(format!("Downloaded installer is incomplete ({downloaded} bytes)."));
    }
    if header_len > 0 && downloaded != header_len {
        let _ = fs::remove_file(&part_path);
        return Err(format!(
            "Downloaded installer size mismatch ({downloaded} / {header_len})."
        ));
    }

    #[cfg(target_os = "windows")]
    {
        let mut magic = [0u8; 2];
        let ok = File::open(&part_path)
            .and_then(|mut f| f.read_exact(&mut magic))
            .is_ok()
            && is_valid_pe_magic(&magic);
        if !ok {
            let _ = fs::remove_file(&part_path);
            return Err("Downloaded file is not a valid Windows executable.".to_string());
        }
    }

    let _ = fs::remove_file(&final_path);
    fs::rename(&part_path, &final_path).map_err(|e| {
        let _ = fs::remove_file(&part_path);
        format!("Failed finalizing downloaded update: {e}")
    })?;
    on_progress(100.0, downloaded, downloaded);
    Ok(final_path)
}

#[cfg(target_os = "windows")]
pub fn launch_windows_installer(setup_exe: &Path) -> Result<(), String> {
    std::process::Command::new(setup_exe)
        .args(["/SILENT", "/SP-", "/CLOSEAPPLICATIONS", "/AUTOUPDATE=1"])
        .spawn()
        .map_err(|e| format!("Failed launching installer: {e}"))?;
    Ok(())
}

#[cfg(not(target_os = "windows"))]
#[allow(dead_code)]
pub fn launch_windows_installer(_setup_exe: &Path) -> Result<(), String> {
    Err("Automatic silent installation is only supported on Windows.".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_compare_semver() {
        assert_eq!(compare_semver("0.3.2", "0.3.1"), Ordering::Greater);
        assert_eq!(compare_semver("v0.10.0", "v0.9.9"), Ordering::Greater);
        assert_eq!(compare_semver("v0.3.2", "0.3.2"), Ordering::Equal);
        assert_eq!(compare_semver("0.3.1", "0.3.2"), Ordering::Less);
        assert_eq!(compare_semver("v1.0.0-beta.1", "0.9.9"), Ordering::Greater);
    }

    #[test]
    fn test_extract_tag_from_location() {
        assert_eq!(
            extract_tag_from_location(
                "https://github.com/b1mabrouk/tinyasr-studio/releases/tag/v0.3.2"
            )
            .as_deref(),
            Some("v0.3.2")
        );
        assert_eq!(
            extract_tag_from_location("/b1mabrouk/tinyasr-studio/releases/tag/v1.2.3?ref=latest")
                .as_deref(),
            Some("v1.2.3")
        );
        assert_eq!(
            extract_tag_from_location("https://github.com/b1mabrouk/tinyasr-studio/releases"),
            None
        );
    }

    #[test]
    fn test_pe_magic_check() {
        assert!(is_valid_pe_magic(b"MZ\x90\x00"));
        assert!(!is_valid_pe_magic(b"PK\x03\x04"));
        assert!(!is_valid_pe_magic(b"M"));
    }
}

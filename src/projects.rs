use crate::config::{projects_dir, SubtitleStyle};
use crate::transcribe::{Cue, TranscribeStats};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ProjectData {
    pub id: String,
    pub name: String,
    pub created_at: u64,
    pub updated_at: u64,
    pub input_mode: String, // "url" | "file"
    pub url: String,
    pub media_path: Option<String>,
    pub stats: Option<TranscribeStats>,
    pub cues: Vec<Cue>,
    pub translate_lang: String,
    pub tr_status: String,
    pub sub_style: SubtitleStyle,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ProjectSummary {
    pub id: String,
    pub name: String,
    pub url: String,
    pub input_mode: String,
    pub detected_lang: String,
    pub cues_count: usize,
    pub has_translations: bool,
    pub has_media: bool,
    pub updated_at: u64,
}

pub fn now_unix_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

pub fn new_project_id() -> String {
    format!("proj_{}", now_unix_ms())
}

pub fn sanitize_id(id: &str) -> Result<String, String> {
    let cleaned: String = id
        .trim()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
        .collect();
    if cleaned.is_empty() || cleaned.len() > 80 {
        return Err("Invalid project ID.".to_string());
    }
    Ok(cleaned)
}

pub fn project_dir_in(base: &Path, id: &str) -> Result<PathBuf, String> {
    Ok(base.join(sanitize_id(id)?))
}

#[allow(dead_code)]
pub fn project_dir(id: &str) -> Result<PathBuf, String> {
    project_dir_in(&projects_dir(), id)
}

pub fn summarize(proj: &ProjectData) -> ProjectSummary {
    let has_translations = proj
        .cues
        .iter()
        .any(|c| c.translation.as_deref().is_some_and(|t| !t.trim().is_empty()));
    let has_media = proj
        .media_path
        .as_deref()
        .is_some_and(|p| Path::new(p).is_file());
    let detected_lang = proj
        .stats
        .as_ref()
        .map(|s| s.detected_lang.clone())
        .unwrap_or_default();
    ProjectSummary {
        id: proj.id.clone(),
        name: if proj.name.trim().is_empty() {
            proj.stats
                .as_ref()
                .map(|s| s.title.clone())
                .filter(|t| !t.trim().is_empty())
                .unwrap_or_else(|| "Untitled Project".to_string())
        } else {
            proj.name.clone()
        },
        url: proj.url.clone(),
        input_mode: if proj.input_mode.is_empty() {
            "url".to_string()
        } else {
            proj.input_mode.clone()
        },
        detected_lang,
        cues_count: proj.cues.len(),
        has_translations,
        has_media,
        updated_at: proj.updated_at,
    }
}

pub fn save_project_in(base: &Path, proj: &mut ProjectData) -> Result<ProjectSummary, String> {
    if proj.id.trim().is_empty() {
        proj.id = new_project_id();
    }
    let clean_id = sanitize_id(&proj.id)?;
    proj.id = clean_id.clone();

    let now = now_unix_ms();
    if proj.created_at == 0 {
        proj.created_at = now;
    }
    proj.updated_at = now;

    if proj.name.trim().is_empty() {
        proj.name = proj
            .stats
            .as_ref()
            .map(|s| s.title.trim().to_string())
            .filter(|s| !s.is_empty())
            .or_else(|| {
                let u = proj.url.trim();
                if !u.is_empty() {
                    Some(u.to_string())
                } else {
                    None
                }
            })
            .unwrap_or_else(|| "Untitled Project".to_string());
    }

    let dir = base.join(&clean_id);
    fs::create_dir_all(&dir).map_err(|e| format!("Failed to create project dir: {e}"))?;
    let tmp_path = dir.join("project.json.tmp");
    let final_path = dir.join("project.json");
    let json = serde_json::to_string_pretty(proj)
        .map_err(|e| format!("Failed to serialize project: {e}"))?;
    fs::write(&tmp_path, json).map_err(|e| format!("Failed to write project temp file: {e}"))?;
    if final_path.exists() {
        let _ = fs::remove_file(&final_path);
    }
    fs::rename(&tmp_path, &final_path)
        .map_err(|e| format!("Failed to finalize project file: {e}"))?;

    Ok(summarize(proj))
}

pub fn save_project(proj: &mut ProjectData) -> Result<ProjectSummary, String> {
    save_project_in(&projects_dir(), proj)
}

/// If `src` lives under the OS temp dir (typical for yt-dlp URL downloads),
/// copies it permanently into `projects/<proj_id>/media.<ext>` so future downloads
/// never overwrite a saved project's video.
pub fn copy_temp_media_to_project(proj_id: &str, src: &Path) -> Result<PathBuf, String> {
    if !src.is_file() {
        return Err("Media file does not exist.".to_string());
    }
    let tmp = std::env::temp_dir();
    let src_canon = fs::canonicalize(src).unwrap_or_else(|_| src.to_path_buf());
    let tmp_canon = fs::canonicalize(&tmp).unwrap_or_else(|_| tmp.clone());
    let is_in_temp = src_canon.starts_with(&tmp_canon)
        || src
            .to_string_lossy()
            .to_ascii_lowercase()
            .contains("tinyasr_studio");
    if !is_in_temp {
        return Ok(src.to_path_buf());
    }

    let dir = project_dir_in(&projects_dir(), proj_id)?;
    fs::create_dir_all(&dir).map_err(|e| format!("Failed to create project dir: {e}"))?;
    let ext = src
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("mp4");
    let dest = dir.join(format!("media.{ext}"));
    if dest != src {
        fs::copy(src, &dest).map_err(|e| format!("Failed to persist project media: {e}"))?;
    }
    Ok(dest)
}

pub fn load_project_in(base: &Path, id: &str) -> Result<ProjectData, String> {
    let dir = project_dir_in(base, id)?;
    let path = dir.join("project.json");
    let raw = fs::read_to_string(&path).map_err(|e| format!("Failed to read project: {e}"))?;
    serde_json::from_str::<ProjectData>(&raw).map_err(|e| format!("Corrupt project JSON: {e}"))
}

pub fn load_project(id: &str) -> Result<ProjectData, String> {
    load_project_in(&projects_dir(), id)
}

pub fn list_projects_in(base: &Path) -> Vec<ProjectSummary> {
    let Ok(entries) = fs::read_dir(base) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for entry in entries.flatten() {
        let dir = entry.path();
        if !dir.is_dir() {
            continue;
        }
        let pj = dir.join("project.json");
        if let Ok(raw) = fs::read_to_string(&pj) {
            if let Ok(proj) = serde_json::from_str::<ProjectData>(&raw) {
                out.push(summarize(&proj));
            }
        }
    }
    out.sort_by(|a, b| b.updated_at.cmp(&a.updated_at));
    out
}

pub fn list_projects() -> Vec<ProjectSummary> {
    list_projects_in(&projects_dir())
}

pub fn delete_project_in(base: &Path, id: &str) -> Result<(), String> {
    let dir = project_dir_in(base, id)?;
    if dir.exists() {
        fs::remove_dir_all(&dir).map_err(|e| format!("Failed to delete project: {e}"))?;
    }
    Ok(())
}

pub fn delete_project(id: &str) -> Result<(), String> {
    delete_project_in(&projects_dir(), id)
}

pub fn rename_project_in(base: &Path, id: &str, new_name: &str) -> Result<ProjectSummary, String> {
    let trimmed = new_name.trim();
    if trimmed.is_empty() {
        return Err("Project name cannot be empty.".to_string());
    }
    let mut proj = load_project_in(base, id)?;
    proj.name = trimmed.to_string();
    save_project_in(base, &mut proj)
}

pub fn rename_project(id: &str, new_name: &str) -> Result<ProjectSummary, String> {
    rename_project_in(&projects_dir(), id, new_name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_project_crud_roundtrip() {
        let base = std::env::temp_dir().join(format!("tinyasr_proj_test_{}", now_unix_ms()));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(&base).unwrap();

        let mut p1 = ProjectData {
            id: "proj_alpha".to_string(),
            name: "Episode 1".to_string(),
            input_mode: "url".to_string(),
            url: "https://youtu.be/abc123".to_string(),
            cues: vec![Cue {
                id: 1,
                start: 0.0,
                end: 2.5,
                text: "Merhaba".to_string(),
                translation: Some("مرحباً".to_string()),
            }],
            ..Default::default()
        };
        let s1 = save_project_in(&base, &mut p1).unwrap();
        assert_eq!(s1.cues_count, 1);
        assert!(s1.has_translations);
        assert_eq!(s1.name, "Episode 1");

        std::thread::sleep(std::time::Duration::from_millis(5));
        let mut p2 = ProjectData {
            id: "proj_beta".to_string(),
            name: "Episode 2".to_string(),
            input_mode: "file".to_string(),
            ..Default::default()
        };
        save_project_in(&base, &mut p2).unwrap();

        let list = list_projects_in(&base);
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].id, "proj_beta");
        assert_eq!(list[1].id, "proj_alpha");

        let renamed = rename_project_in(&base, "proj_alpha", "Teşkilat Ep 1").unwrap();
        assert_eq!(renamed.name, "Teşkilat Ep 1");

        let loaded = load_project_in(&base, "proj_alpha").unwrap();
        assert_eq!(loaded.name, "Teşkilat Ep 1");
        assert_eq!(loaded.cues[0].translation.as_deref(), Some("مرحباً"));

        assert!(sanitize_id("../escape").is_ok()); // stripped safely
        assert_eq!(sanitize_id("../escape").unwrap(), "escape");

        delete_project_in(&base, "proj_alpha").unwrap();
        let list_after = list_projects_in(&base);
        assert_eq!(list_after.len(), 1);
        assert_eq!(list_after[0].id, "proj_beta");

        let _ = fs::remove_dir_all(&base);
    }
}

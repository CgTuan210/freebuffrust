use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use freebuff_protocol::RecentProject;

const MAX_RECENT_PROJECTS: usize = 10;

pub fn home_dir() -> PathBuf {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
}

/// Match `cli/src/utils/config-dir.ts`: `FREEBUFF_CONFIG_DIR` (if absolute) or
/// `CODEBUFF_CONFIG_DIR` (test override) or `$HOME/.config/manicode`.
pub fn config_dir() -> PathBuf {
    for var in ["FREEBUFF_CONFIG_DIR", "CODEBUFF_CONFIG_DIR"] {
        if let Ok(val) = std::env::var(var) {
            let p = PathBuf::from(&val);
            if p.is_absolute() {
                return p;
            }
        }
    }
    home_dir().join(".config").join("manicode")
}

/// Match `sdk/src/byok.ts`: `$HOME/.config/freebuff/byok`.
pub fn byok_dir() -> PathBuf {
    if let Ok(xdg) = std::env::var("XDG_CONFIG_HOME") {
        let p = PathBuf::from(xdg);
        if p.is_absolute() {
            return p.join("freebuff").join("byok");
        }
    }
    home_dir().join(".config").join("freebuff").join("byok")
}

/// Stable per-project storage directory under `<config_dir>/projects/<slug>-<hash>`.
pub fn project_data_dir(config_root: &Path, project_root: &Path) -> PathBuf {
    let canon = fs::canonicalize(project_root).unwrap_or_else(|_| project_root.to_path_buf());
    let name = canon
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("project")
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '-' })
        .collect::<String>();
    let digest = crate::device_key::sha256_hex(canon.to_string_lossy().as_bytes());
    let short_hash = digest[..12].to_string();
    config_root
        .join("projects")
        .join(format!("{name}-{short_hash}"))
}

/// Ensure a directory exists with owner-only `0o700` permissions on Unix.
pub fn ensure_private_dir(dir: &Path) -> Result<(), String> {
    fs::create_dir_all(dir)
        .map_err(|e| format!("Failed to create dir {}: {e}", dir.display()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(dir, fs::Permissions::from_mode(0o700));
    }
    Ok(())
}

/// Atomically write bytes to `target` via sibling temp file + rename, applying `0o600` on Unix.
pub fn write_private_file_atomic(target: &Path, bytes: &[u8]) -> Result<(), String> {
    if let Some(parent) = target.parent() {
        ensure_private_dir(parent)?;
    }
    let tmp = target.with_file_name(format!(
        ".{}.{}.tmp",
        target
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("freebuff"),
        uuid::Uuid::new_v4()
    ));
    fs::write(&tmp, bytes)
        .map_err(|e| format!("Failed to write temp file {}: {e}", tmp.display()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(&tmp, fs::Permissions::from_mode(0o600));
    }
    fs::rename(&tmp, target).map_err(|e| {
        let _ = fs::remove_file(&tmp);
        format!("Failed to rename {} into {}: {e}", tmp.display(), target.display())
    })?;
    Ok(())
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StoredByokSelection {
    pub id: String,
    pub revision: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Settings {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub freebuff_model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub freebuff_model_key: Option<String>,
    #[serde(default, skip_serializing_if = "std::collections::HashMap::is_empty")]
    pub freebuff_reasoning_efforts: std::collections::HashMap<String, String>,
    #[serde(default, skip_serializing_if = "std::collections::HashMap::is_empty")]
    pub freebuff_catalog_reasoning_efforts: std::collections::HashMap<String, String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub byok_connection: Option<StoredByokSelection>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub byok_reasoning_effort: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub theme: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub has_submitted_first_prompt: Option<bool>,
}

pub fn load_settings(config_root: &Path) -> Settings {
    let path = config_root.join("settings.json");
    fs::read_to_string(path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

pub fn save_settings(config_root: &Path, settings: &Settings) -> Result<(), String> {
    let path = config_root.join("settings.json");
    let data = serde_json::to_vec_pretty(settings).map_err(|e| e.to_string())?;
    write_private_file_atomic(&path, &data)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct DiskRecentProject {
    path: String,
    last_opened: i64,
}

pub fn load_recent_projects(config_root: &Path) -> Vec<RecentProject> {
    let path = config_root.join("recent-projects.json");
    let Ok(raw) = fs::read_to_string(path) else {
        return Vec::new();
    };
    let Ok(mut items) = serde_json::from_str::<Vec<DiskRecentProject>>(&raw) else {
        return Vec::new();
    };
    items.retain(|p| Path::new(&p.path).exists());
    items.sort_by_key(|a| std::cmp::Reverse(a.last_opened));
    items
        .into_iter()
        .take(MAX_RECENT_PROJECTS)
        .map(|p| RecentProject {
            path: p.path,
            last_opened: p.last_opened,
        })
        .collect()
}

pub fn save_recent_project(config_root: &Path, project_path: &Path) -> Result<(), String> {
    if !project_path.exists() {
        return Ok(());
    }
    let canon = fs::canonicalize(project_path).unwrap_or_else(|_| project_path.to_path_buf());
    let key = canon.display().to_string();
    let now_ms = chrono::Utc::now().timestamp_millis();
    let mut items = load_recent_projects(config_root);
    items.retain(|p| p.path != key);
    items.insert(
        0,
        RecentProject {
            path: key,
            last_opened: now_ms,
        },
    );
    items.truncate(MAX_RECENT_PROJECTS);
    let disk: Vec<DiskRecentProject> = items
        .into_iter()
        .map(|p| DiskRecentProject {
            path: p.path,
            last_opened: p.last_opened,
        })
        .collect();
    let data = serde_json::to_vec_pretty(&disk).map_err(|e| e.to_string())?;
    write_private_file_atomic(&config_root.join("recent-projects.json"), &data)
}

/// Mirror `cli/src/utils/project-picker.ts`: show picker when launched in home dir or root.
pub fn should_show_project_picker(cwd: &Path) -> bool {
    let home = home_dir();
    let canon_cwd = fs::canonicalize(cwd).unwrap_or_else(|_| cwd.to_path_buf());
    let canon_home = fs::canonicalize(&home).unwrap_or(home);
    canon_cwd == canon_home || canon_cwd.parent().is_none()
}

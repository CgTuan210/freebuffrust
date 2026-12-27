use std::collections::HashMap;
use std::fs;
use std::path::Path;

use freebuff_protocol::UserInfo;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::config::write_private_file_atomic;

/// Matches `cli/src/utils/auth.ts` `credentials.json` profile format (`default` key).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StoredUser {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    #[serde(default)]
    pub name: Option<String>,
    pub email: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auth_token: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub token_store: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fingerprint_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fingerprint_hash: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub credits: Option<f64>,
}

impl StoredUser {
    pub fn to_user_info(&self) -> UserInfo {
        UserInfo {
            id: self.id.clone(),
            name: self.name.clone().unwrap_or_default(),
            email: self.email.clone(),
            credits: self.credits,
        }
    }
}

pub fn credentials_path(config_root: &Path) -> std::path::PathBuf {
    config_root.join("credentials.json")
}

pub fn load_credentials(config_root: &Path) -> Option<StoredUser> {
    let path = credentials_path(config_root);
    if let Ok(raw) = fs::read_to_string(&path) {
        if let Ok(map) = serde_json::from_str::<HashMap<String, Value>>(&raw) {
            if let Some(profile) = map.get("default") {
                if let Ok(user) = serde_json::from_value::<StoredUser>(profile.clone()) {
                    if !user.auth_token.as_deref().unwrap_or("").is_empty() {
                        return Some(user);
                    }
                }
            }
        }
    }
    if let Ok(env_key) = std::env::var("CODEBUFF_API_KEY") {
        let trimmed = env_key.trim();
        if !trimmed.is_empty() {
            return Some(StoredUser {
                id: None,
                name: Some("API Key".to_string()),
                email: "api-key@freebuff.com".to_string(),
                auth_token: Some(trimmed.to_string()),
                token_store: Some("env".to_string()),
                fingerprint_id: None,
                fingerprint_hash: None,
                credits: None,
            });
        }
    }
    None
}

pub fn save_credentials(config_root: &Path, user: &StoredUser) -> Result<(), String> {
    let path = credentials_path(config_root);
    let mut map: HashMap<String, Value> = fs::read_to_string(&path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default();
    let val = serde_json::to_value(user).map_err(|e| e.to_string())?;
    map.insert("default".to_string(), val);
    let data = serde_json::to_vec_pretty(&map).map_err(|e| e.to_string())?;
    write_private_file_atomic(&path, &data)
}

pub fn clear_credentials(config_root: &Path) -> Result<(), String> {
    let path = credentials_path(config_root);
    if !path.exists() {
        return Ok(());
    }
    let mut map: HashMap<String, Value> = fs::read_to_string(&path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default();
    map.remove("default");
    if map.is_empty() {
        let _ = fs::remove_file(&path);
        Ok(())
    } else {
        let data = serde_json::to_vec_pretty(&map).map_err(|e| e.to_string())?;
        write_private_file_atomic(&path, &data)
    }
}

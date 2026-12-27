use std::fs;
use std::path::{Path, PathBuf};

use freebuff_protocol::ByokSelection;
use serde::{Deserialize, Serialize};

use crate::config::write_private_file_atomic;

pub const OPENROUTER_DEFAULT_BASE_URL: &str = "https://openrouter.ai/api/v1";

/// Machine-local BYOK connection metadata matching `sdk/src/byok.ts`.
/// Credentials MUST remain `env:VAR_NAME` references — raw API keys are never persisted.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ByokConnection {
    pub id: String,
    pub revision: u64,
    pub name: String,
    pub provider: String, // "openrouter" | "openai-compatible"
    pub model: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context_window: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_output_tokens: Option<u32>,
    pub credential_ref: String,
    pub created_at: String,
    pub updated_at: String,
}

impl ByokConnection {
    pub fn to_selection(&self) -> ByokSelection {
        ByokSelection {
            id: self.id.clone(),
            revision: self.revision,
            provider: Some(self.provider.clone()),
            model: Some(self.model.clone()),
        }
    }

    pub fn effective_base_url(&self) -> String {
        if let Some(url) = self.base_url.as_deref().filter(|s| !s.trim().is_empty()) {
            url.trim_end_matches('/').to_string()
        } else {
            OPENROUTER_DEFAULT_BASE_URL.to_string()
        }
    }

    /// Resolve `env:VAR_NAME` at runtime only. Never writes secret to disk.
    pub fn resolve_api_key(&self) -> Result<String, String> {
        let Some(var_name) = self.credential_ref.strip_prefix("env:") else {
            return Err(format!(
                "Unsupported credential ref `{}` in pure Rust runtime (use `env:VAR_NAME`).",
                self.credential_ref
            ));
        };
        let key = std::env::var(var_name)
            .map_err(|_| format!("Environment variable `{var_name}` is not set for BYOK `{}`", self.name))?;
        if key.trim().is_empty() {
            return Err(format!("Environment variable `{var_name}` is empty"));
        }
        Ok(key)
    }
}

pub fn connections_path(byok_root: &Path) -> PathBuf {
    byok_root.join("connections.json")
}

pub fn load_connections(byok_root: &Path) -> Vec<ByokConnection> {
    let path = connections_path(byok_root);
    fs::read_to_string(path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

pub fn save_connections(byok_root: &Path, list: &[ByokConnection]) -> Result<(), String> {
    let bytes = serde_json::to_vec_pretty(list).map_err(|e| e.to_string())?;
    write_private_file_atomic(&connections_path(byok_root), &bytes)
}

pub fn validate_env_ref(cred_ref: &str) -> Result<(), String> {
    let Some(var) = cred_ref.strip_prefix("env:") else {
        return Err("Credential reference must start with `env:` (raw API keys are never persisted).".to_string());
    };
    let valid = !var.is_empty()
        && var
            .chars()
            .next()
            .map(|c| c.is_ascii_alphabetic() || c == '_')
            .unwrap_or(false)
        && var.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
    if !valid {
        return Err(format!("Invalid environment variable name in `{cred_ref}`"));
    }
    Ok(())
}

pub fn format_byok_summary(list: &[ByokConnection], selected: Option<&ByokSelection>) -> String {
    if list.is_empty() {
        return "No BYOK connections configured.\nUse: /byok add <openrouter|openai-compatible> <model> env:<VAR_NAME> [baseUrl]".to_string();
    }
    let mut lines = Vec::with_capacity(list.len() + 2);
    lines.push("BYOK connections (keys stored as env: references only):".to_string());
    for c in list {
        let active = selected.map(|s| s.id == c.id).unwrap_or(false);
        let mark = if active { "●" } else { "○" };
        let base = c.base_url.as_deref().unwrap_or("default");
        lines.push(format!(
            "  {mark} {} [{}] {} / {} ({}, base: {base})",
            c.name, c.id, c.provider, c.model, c.credential_ref
        ));
    }
    lines.join("\n")
}

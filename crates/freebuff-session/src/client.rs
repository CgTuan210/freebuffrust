use std::sync::{Arc, Mutex};
use std::time::Duration;

use freebuff_protocol::ModelCatalogEntry;
use reqwest::Client;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::credentials::StoredUser;
use crate::device_key::{registration_scope, DeviceSigner};

pub const DEFAULT_API_BASE_URL: &str = "https://www.codebuff.com";
pub const CATALOG_PROTOCOL_HEADER: &str = "x-freebuff-catalog-protocol";
pub const CATALOG_PROTOCOL_VERSION: &str = "1";
pub const CATALOG_STALE_ERROR: &str = "freebuff_catalog_stale";

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LoginCodeResponse {
    pub login_url: String,
    pub fingerprint_id: String,
    pub fingerprint_hash: String,
    #[serde(default)]
    pub expires_at: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct LoginStatusResponse {
    #[serde(default)]
    pub user: Option<StoredUser>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CatalogRow {
    pub key: String,
    pub handle: String,
    pub display_name: String,
    #[serde(default)]
    pub tagline: Option<String>,
    #[serde(default)]
    pub warning: Option<String>,
    #[serde(default)]
    pub efforts: Vec<String>,
    #[serde(default)]
    pub default_effort: Option<String>,
    #[serde(default)]
    pub free: Option<bool>,
    #[serde(default)]
    pub available: Option<bool>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CatalogResponse {
    #[serde(default)]
    pub fetch_id: Option<String>,
    #[serde(default)]
    pub models: Vec<CatalogRow>,
}

#[derive(Debug, Clone, Default)]
pub struct FreebuffSessionInfo {
    pub status: Option<String>,
    pub active_model: Option<String>,
    pub instance_id: Option<String>,
    pub expires_at: Option<String>,
    pub queue_position: Option<u32>,
    pub refund: Option<f64>,
    pub message: Option<String>,
    pub slot_active: bool,
}

/// Built-in fallback model list matching Freebuff's compiled catalog when offline or unreachable.
pub fn fallback_models() -> Vec<ModelCatalogEntry> {
    vec![
        ModelCatalogEntry {
            id: "deepseek/deepseek-v4-flash".to_string(),
            label: "DeepSeek V4 Flash".to_string(),
            description: Some("Fast free coding model".to_string()),
            reasoning_efforts: vec!["low".into(), "high".into(), "max".into()],
            default_reasoning_effort: Some("high".into()),
            free: true,
            available: true,
            price_label: Some("FREE".to_string()),
        },
        ModelCatalogEntry {
            id: "deepseek/deepseek-v4-pro".to_string(),
            label: "DeepSeek V4 Pro".to_string(),
            description: Some("Deep reasoning model".to_string()),
            reasoning_efforts: vec!["low".into(), "high".into(), "max".into()],
            default_reasoning_effort: Some("high".into()),
            free: false,
            available: true,
            price_label: Some("PREMIUM".to_string()),
        },
        ModelCatalogEntry {
            id: "mimo/mimo-v2.5".to_string(),
            label: "MiMo 2.6 Flash".to_string(),
            description: Some("Unlimited lightweight fallback".to_string()),
            reasoning_efforts: Vec::new(),
            default_reasoning_effort: None,
            free: true,
            available: true,
            price_label: Some("FREE".to_string()),
        },
    ]
}

#[derive(Clone)]
pub struct FreebuffCloudClient {
    http: Client,
    base_url: String,
    signer: Option<Arc<Mutex<DeviceSigner>>>,
    held_fetch_id: Arc<Mutex<Option<String>>>,
}

impl FreebuffCloudClient {
    pub fn new(base_url: impl Into<String>, signer: Option<Arc<Mutex<DeviceSigner>>>) -> Result<Self, String> {
        let http = Client::builder()
            .timeout(Duration::from_secs(30))
            .build()
            .map_err(|e| format!("Failed to build HTTP client: {e}"))?;
        let base_url = base_url.into().trim_end_matches('/').to_string();
        Ok(Self {
            http,
            base_url,
            signer,
            held_fetch_id: Arc::new(Mutex::new(None)),
        })
    }

    pub fn base_url(&self) -> &str {
        &self.base_url
    }

    pub fn held_fetch_id(&self) -> Option<String> {
        self.held_fetch_id.lock().ok().and_then(|g| g.clone())
    }

    pub async fn start_login_code(&self, fingerprint_id: &str) -> Result<LoginCodeResponse, String> {
        let url = format!("{}/api/auth/cli/code", self.base_url);
        let resp = self
            .http
            .post(&url)
            .json(&json!({ "fingerprintId": fingerprint_id }))
            .send()
            .await
            .map_err(|e| format!("Login code request failed: {e}"))?;
        if !resp.status().is_success() {
            let status = resp.status();
            let text = resp.text().await.unwrap_or_default();
            return Err(format!("Login code failed ({status}): {text}"));
        }
        resp.json::<LoginCodeResponse>()
            .await
            .map_err(|e| format!("Invalid login code response: {e}"))
    }

    pub async fn poll_login_status(
        &self,
        fingerprint_id: &str,
        fingerprint_hash: &str,
        expires_at: &str,
    ) -> Result<Option<StoredUser>, String> {
        let url = format!("{}/api/auth/cli/status", self.base_url);
        let resp = self
            .http
            .get(&url)
            .query(&[
                ("fingerprintId", fingerprint_id),
                ("fingerprintHash", fingerprint_hash),
                ("expiresAt", expires_at),
            ])
            .send()
            .await
            .map_err(|e| format!("Login poll failed: {e}"))?;
        if resp.status().as_u16() == 401 || resp.status().as_u16() == 404 {
            return Ok(None);
        }
        if !resp.status().is_success() {
            return Err(format!("Login poll HTTP {}", resp.status()));
        }
        let body: LoginStatusResponse = resp
            .json()
            .await
            .map_err(|e| format!("Invalid login status JSON: {e}"))?;
        Ok(body.user)
    }

    pub async fn logout(&self, auth_token: &str) -> Result<(), String> {
        let url = format!("{}/api/auth/cli/logout", self.base_url);
        let _ = self
            .http
            .post(&url)
            .bearer_auth(auth_token)
            .send()
            .await;
        Ok(())
    }

    pub async fn fetch_me(&self, auth_token: &str) -> Result<Value, String> {
        let url = format!("{}/api/v1/me", self.base_url);
        let resp = self
            .http
            .get(&url)
            .bearer_auth(auth_token)
            .send()
            .await
            .map_err(|e| format!("/api/v1/me failed: {e}"))?;
        if !resp.status().is_success() {
            return Err(format!("/api/v1/me HTTP {}", resp.status()));
        }
        resp.json().await.map_err(|e| e.to_string())
    }

    async fn ensure_device_key_registered(
        &self,
        auth_token: &str,
        account_id: Option<&str>,
    ) -> Option<String> {
        let signer_arc = self.signer.as_ref()?;
        let scope = registration_scope(&self.base_url, account_id, auth_token);
        let pub_b64 = {
            let guard = signer_arc.lock().ok()?;
            if let Some(id) = guard.key_id_for(&scope) {
                return Some(id.to_string());
            }
            guard.public_key_b64().to_string()
        };

        let url = format!("{}/api/v1/freebuff/device-keys", self.base_url);
        let resp = self
            .http
            .post(&url)
            .bearer_auth(auth_token)
            .json(&json!({ "publicKey": pub_b64, "client": "desktop" }))
            .send()
            .await
            .ok()?;
        if !resp.status().is_success() {
            return None;
        }
        let body: Value = resp.json().await.ok()?;
        let key_id = body.get("keyId").and_then(|v| v.as_str())?.to_string();
        if let Ok(mut guard) = signer_arc.lock() {
            let _ = guard.record_registration(scope, key_id.clone());
        }
        Some(key_id)
    }

    pub fn sign_request_headers(
        &self,
        auth_token: &str,
        account_id: Option<&str>,
        method: &str,
        url_path: &str,
        body: &[u8],
    ) -> Vec<(String, String)> {
        let Some(signer_arc) = self.signer.as_ref() else {
            return Vec::new();
        };
        let scope = registration_scope(&self.base_url, account_id, auth_token);
        let fetch_id = self.held_fetch_id();
        let Ok(guard) = signer_arc.lock() else {
            return Vec::new();
        };
        let Some(key_id) = guard.key_id_for(&scope) else {
            return Vec::new();
        };
        guard.sign_headers(key_id, method, url_path, body, fetch_id.as_deref())
    }

    pub async fn fetch_model_catalog(
        &self,
        auth_token: &str,
        account_id: Option<&str>,
    ) -> Result<(CatalogResponse, Vec<ModelCatalogEntry>), String> {
        let _ = self.ensure_device_key_registered(auth_token, account_id).await;
        let path = "/api/v1/freebuff/models";
        let url = format!("{}{}", self.base_url, path);
        let mut req = self
            .http
            .get(&url)
            .bearer_auth(auth_token)
            .header(CATALOG_PROTOCOL_HEADER, CATALOG_PROTOCOL_VERSION);
        for (k, v) in self.sign_request_headers(auth_token, account_id, "GET", path, &[]) {
            req = req.header(k, v);
        }

        let resp = req
            .send()
            .await
            .map_err(|e| format!("Catalog fetch failed: {e}"))?;
        if !resp.status().is_success() {
            return Err(format!("Catalog HTTP {}", resp.status()));
        }
        let cat: CatalogResponse = resp
            .json()
            .await
            .map_err(|e| format!("Invalid catalog JSON: {e}"))?;
        if let Ok(mut g) = self.held_fetch_id.lock() {
            *g = cat.fetch_id.clone();
        }
        let entries = cat
            .models
            .iter()
            .map(|r| {
                let is_free = r.free.unwrap_or(false);
                ModelCatalogEntry {
                    id: r.handle.clone(),
                    label: r.display_name.clone(),
                    description: r.tagline.clone().or_else(|| r.warning.clone()),
                    reasoning_efforts: r.efforts.clone(),
                    default_reasoning_effort: r.default_effort.clone(),
                    free: is_free,
                    available: r.available.unwrap_or(true),
                    price_label: if is_free {
                        Some("FREE".to_string())
                    } else {
                        None
                    },
                }
            })
            .collect();
        Ok((cat, entries))
    }

    pub async fn start_session(
        &self,
        auth_token: &str,
        account_id: Option<&str>,
        model: &str,
    ) -> Result<FreebuffSessionInfo, String> {
        let first = self.post_session_once(auth_token, account_id, model).await;
        match first {
            Err(ref e) if e.contains(CATALOG_STALE_ERROR) => {
                // Single catalog refresh retry matching Freebuff's catalog protocol.
                let (_, entries) = self.fetch_model_catalog(auth_token, account_id).await?;
                let next_model = entries
                    .first()
                    .map(|e| e.id.as_str())
                    .unwrap_or(model);
                self.post_session_once(auth_token, account_id, next_model).await
            }
            other => other,
        }
    }

    async fn post_session_once(
        &self,
        auth_token: &str,
        account_id: Option<&str>,
        model: &str,
    ) -> Result<FreebuffSessionInfo, String> {
        let path = "/api/v1/freebuff/session";
        let url = format!("{}{}", self.base_url, path);
        let mut req = self
            .http
            .post(&url)
            .bearer_auth(auth_token)
            .header(CATALOG_PROTOCOL_HEADER, CATALOG_PROTOCOL_VERSION)
            .header("x-freebuff-model", model);
        for (k, v) in self.sign_request_headers(auth_token, account_id, "POST", path, &[]) {
            req = req.header(k, v);
        }
        let resp = req
            .send()
            .await
            .map_err(|e| format!("Session POST failed: {e}"))?;
        let status = resp.status();
        let text = resp.text().await.unwrap_or_default();
        if status.as_u16() == 409 && text.contains(CATALOG_STALE_ERROR) {
            return Err(format!("409 {CATALOG_STALE_ERROR}: {text}"));
        }
        if !status.is_success() {
            return Err(format!("Session HTTP {status}: {text}"));
        }
        let val: Value = serde_json::from_str(&text).unwrap_or_default();
        Ok(parse_session_info(&val))
    }

    pub async fn get_session(
        &self,
        auth_token: &str,
        account_id: Option<&str>,
    ) -> Result<FreebuffSessionInfo, String> {
        let path = "/api/v1/freebuff/session";
        let url = format!("{}{}", self.base_url, path);
        let mut req = self
            .http
            .get(&url)
            .bearer_auth(auth_token)
            .header(CATALOG_PROTOCOL_HEADER, CATALOG_PROTOCOL_VERSION);
        for (k, v) in self.sign_request_headers(auth_token, account_id, "GET", path, &[]) {
            req = req.header(k, v);
        }
        let resp = req
            .send()
            .await
            .map_err(|e| format!("Session GET failed: {e}"))?;
        if !resp.status().is_success() {
            return Err(format!("Session GET HTTP {}", resp.status()));
        }
        let val: Value = resp.json().await.unwrap_or_default();
        Ok(parse_session_info(&val))
    }

    pub async fn end_session(
        &self,
        auth_token: &str,
        account_id: Option<&str>,
    ) -> Result<(), String> {
        let path = "/api/v1/freebuff/session";
        let url = format!("{}{}", self.base_url, path);
        let mut req = self.http.delete(&url).bearer_auth(auth_token);
        for (k, v) in self.sign_request_headers(auth_token, account_id, "DELETE", path, &[]) {
            req = req.header(k, v);
        }
        let _ = req.send().await;
        Ok(())
    }

    pub async fn submit_feedback(
        &self,
        auth_token: Option<&str>,
        text: &str,
        category: &str,
    ) -> Result<(), String> {
        let url = format!("{}/api/v1/feedback", self.base_url);
        let mut req = self
            .http
            .post(&url)
            .json(&json!({ "text": text, "category": category, "client": "freebuff-desktop-rs" }));
        if let Some(tok) = auth_token {
            req = req.bearer_auth(tok);
        }
        let resp = req
            .send()
            .await
            .map_err(|e| format!("Feedback failed: {e}"))?;
        if !resp.status().is_success() {
            return Err(format!("Feedback HTTP {}", resp.status()));
        }
        Ok(())
    }
}

fn parse_session_info(val: &Value) -> FreebuffSessionInfo {
    let status = val.get("status").and_then(|v| v.as_str()).map(String::from);
    let slot_active = matches!(status.as_deref(), Some("active") | Some("admitted"));
    FreebuffSessionInfo {
        status,
        active_model: val.get("model").and_then(|v| v.as_str()).map(String::from),
        instance_id: val
            .get("instanceId")
            .or_else(|| val.get("instance_id"))
            .and_then(|v| v.as_str())
            .map(String::from),
        expires_at: val
            .get("expiresAt")
            .or_else(|| val.get("expires_at"))
            .and_then(|v| v.as_str())
            .map(String::from),
        queue_position: val
            .get("position")
            .or_else(|| val.get("queuePosition"))
            .and_then(|v| v.as_u64())
            .map(|n| n as u32),
        refund: val.get("refund").and_then(|v| v.as_f64()),
        message: val.get("message").and_then(|v| v.as_str()).map(String::from),
        slot_active,
    }
}

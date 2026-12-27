use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use freebuff_protocol::ModelCatalogEntry;
use reqwest::Client;
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{json, Value};

use crate::credentials::StoredUser;
use crate::device_key::{registration_scope, DeviceSigner, CATALOG_FETCH_HEADER};

pub const DEFAULT_API_BASE_URL: &str = "https://www.codebuff.com";
pub const CATALOG_PROTOCOL_HEADER: &str = "x-freebuff-catalog-protocol";
pub const CATALOG_PROTOCOL_VERSION: &str = "1";
pub const CATALOG_STALE_ERROR: &str = "freebuff_catalog_stale";
pub const FREEBUFF_CLIENT_HEADER: &str = "x-freebuff-client";
pub const FREEBUFF_CLIENT_CLI: &str = "cli";
pub const FREEBUFF_MULTI_SESSION_HEADER: &str = "x-freebuff-multi-session";
pub const FREEBUFF_PURCHASE_CONTINUITY_HEADER: &str = "x-freebuff-purchase-continuity";
pub const FREEBUFF_INSTANCE_HEADER: &str = "x-freebuff-instance-id";
pub const FREEBUFF_DESKTOP_ATTEMPT_HEADER: &str = "x-freebuff-desktop-attempt-id";
pub const FREEBUFF_WALLET_SPEND_LIMIT_HEADER: &str = "x-freebuff-wallet-spend-limit";
pub const FREEBUFF_HEARTBEAT_HEADER: &str = "x-freebuff-heartbeat";
pub const FREEBUFF_INCLUDE_UNUSED_RATE_LIMITS_HEADER: &str = "x-freebuff-include-unused-rate-limits";
pub const FREEBUFF_MODEL_HEADER: &str = "x-freebuff-model";
pub const FREEBUFF_SESSION_ADMISSION_PATH: &str = "/api/v1/freebuff/session/admission";
pub const FREEBUFF_SESSION_PATH: &str = "/api/v1/freebuff/session";
pub const FREEBUFF_CLI_CLAIM_PREFIX: &str = "cli:";

fn deserialize_opt_string_or_num<'de, D>(deserializer: D) -> Result<Option<String>, D::Error>
where
    D: Deserializer<'de>,
{
    let val: Option<Value> = Option::deserialize(deserializer)?;
    Ok(match val {
        None | Some(Value::Null) => None,
        Some(Value::String(s)) => Some(s),
        Some(Value::Number(n)) => Some(n.to_string()),
        Some(other) => Some(other.to_string()),
    })
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LoginCodeResponse {
    pub login_url: String,
    #[serde(default)]
    pub fingerprint_id: Option<String>,
    pub fingerprint_hash: String,
    #[serde(default, deserialize_with = "deserialize_opt_string_or_num")]
    pub expires_at: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct LoginStatusResponse {
    #[serde(default)]
    pub user: Option<StoredUser>,
}

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
pub struct CatalogBadge {
    pub label: String,
    #[serde(default)]
    pub kind: Option<String>,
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
    pub premium: Option<bool>,
    #[serde(default)]
    pub free: Option<bool>,
    #[serde(default)]
    pub access: Option<String>,
    #[serde(default)]
    pub opens_at: Option<i64>,
    #[serde(default)]
    pub available: Option<bool>,
    #[serde(default)]
    pub badges: Vec<CatalogBadge>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CatalogResponse {
    #[serde(default)]
    pub fetch_id: Option<String>,
    #[serde(default)]
    pub issued_at: Option<i64>,
    #[serde(default)]
    pub recommended_key: Option<String>,
    #[serde(default)]
    pub fallback_key: Option<String>,
    #[serde(default, alias = "models")]
    pub rows: Vec<CatalogRow>,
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
            price_label: Some("PRO".to_string()),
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

fn attempt_id_for(instance_id: &str) -> Option<&str> {
    instance_id.strip_prefix(FREEBUFF_CLI_CLAIM_PREFIX)
}

#[derive(Clone)]
pub struct FreebuffCloudClient {
    http: Client,
    base_url: String,
    signer: Option<Arc<Mutex<DeviceSigner>>>,
    held_fetch_id: Arc<Mutex<Option<String>>>,
    key_to_handle: Arc<Mutex<HashMap<String, String>>>,
}

impl FreebuffCloudClient {
    pub fn new(
        base_url: impl Into<String>,
        signer: Option<Arc<Mutex<DeviceSigner>>>,
    ) -> Result<Self, String> {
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
            key_to_handle: Arc::new(Mutex::new(HashMap::new())),
        })
    }

    pub fn base_url(&self) -> &str {
        &self.base_url
    }

    pub fn held_fetch_id(&self) -> Option<String> {
        self.held_fetch_id.lock().ok().and_then(|g| g.clone())
    }

    pub fn is_catalog_mode(&self) -> bool {
        self.key_to_handle
            .lock()
            .map(|g| !g.is_empty())
            .unwrap_or(false)
    }

    /// Resolve a UI-selected stable catalog `key` into the wire `handle` (`fbm1.*`).
    /// Falls back to returning `key_or_id` verbatim in fallback/compiled mode.
    pub fn resolve_model_handle(&self, key_or_id: &str) -> String {
        self.key_to_handle
            .lock()
            .ok()
            .and_then(|g| g.get(key_or_id).cloned())
            .unwrap_or_else(|| key_or_id.to_string())
    }

    pub async fn start_login_code(
        &self,
        fingerprint_id: &str,
    ) -> Result<LoginCodeResponse, String> {
        let url = format!("{}/api/auth/cli/code", self.base_url);
        let resp = self
            .http
            .post(&url)
            .header("accept", "application/json")
            .json(&json!({ "fingerprintId": fingerprint_id }))
            .send()
            .await
            .map_err(|e| format!("Login code request failed: {e}"))?;
        if !resp.status().is_success() {
            let status = resp.status();
            let text = resp.text().await.unwrap_or_default();
            return Err(format!("Login code failed ({status}): {text}"));
        }
        let mut parsed = resp
            .json::<LoginCodeResponse>()
            .await
            .map_err(|e| format!("Invalid login code response: {e}"))?;
        // Real server does not echo fingerprintId back; store the one we sent.
        if parsed
            .fingerprint_id
            .as_deref()
            .unwrap_or("")
            .is_empty()
        {
            parsed.fingerprint_id = Some(fingerprint_id.to_string());
        }
        Ok(parsed)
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
            .header("accept", "application/json")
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
        let Some(mut user) = body.user else {
            return Ok(None);
        };
        if user.auth_token.as_deref().unwrap_or("").is_empty() {
            return Ok(None);
        }
        if user.fingerprint_id.is_none() {
            user.fingerprint_id = Some(fingerprint_id.to_string());
        }
        if user.fingerprint_hash.is_none() {
            user.fingerprint_hash = Some(fingerprint_hash.to_string());
        }
        Ok(Some(user))
    }

    pub async fn logout(&self, auth_token: &str) -> Result<(), String> {
        let url = format!("{}/api/auth/cli/logout", self.base_url);
        let _ = self
            .http
            .post(&url)
            .bearer_auth(auth_token)
            .json(&json!({}))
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
            .header("accept", "application/json")
            .query(&[("fields", "id,email,discord_id")])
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
            .json(&json!({ "publicKey": pub_b64, "client": FREEBUFF_CLIENT_CLI }))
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

    pub fn forget_device_key_registration(
        &self,
        auth_token: &str,
        account_id: Option<&str>,
    ) {
        if let Some(signer_arc) = self.signer.as_ref() {
            let scope = registration_scope(&self.base_url, account_id, auth_token);
            if let Ok(mut guard) = signer_arc.lock() {
                let _ = guard.forget_registration(&scope);
            }
        }
    }

    pub fn sign_request_headers_with_fetch(
        &self,
        auth_token: &str,
        account_id: Option<&str>,
        method: &str,
        url_path: &str,
        body: &[u8],
        fetch_id: Option<&str>,
    ) -> Vec<(String, String)> {
        let Some(signer_arc) = self.signer.as_ref() else {
            return Vec::new();
        };
        let scope = registration_scope(&self.base_url, account_id, auth_token);
        let Ok(guard) = signer_arc.lock() else {
            return Vec::new();
        };
        let Some(key_id) = guard.key_id_for(&scope) else {
            return Vec::new();
        };
        guard.sign_headers(key_id, method, url_path, body, fetch_id)
    }

    pub fn sign_request_headers(
        &self,
        auth_token: &str,
        account_id: Option<&str>,
        method: &str,
        url_path: &str,
        body: &[u8],
    ) -> Vec<(String, String)> {
        let fetch_id = self.held_fetch_id();
        self.sign_request_headers_with_fetch(
            auth_token,
            account_id,
            method,
            url_path,
            body,
            fetch_id.as_deref(),
        )
    }

    /// Completion headers matching `cli/src/utils/freebuff-device-key.ts`:
    /// in catalog mode, emits `x-freebuff-catalog-fetch` once plus the 3 Ed25519 device headers.
    pub fn completion_request_headers(
        &self,
        auth_token: &str,
        account_id: Option<&str>,
        url_path: &str,
        body: &[u8],
    ) -> Vec<(String, String)> {
        if !self.is_catalog_mode() {
            return Vec::new();
        }
        let fetch_id = self.held_fetch_id();
        let mut headers = Vec::with_capacity(4);
        if let Some(ref fid) = fetch_id {
            if !fid.is_empty() {
                headers.push((CATALOG_FETCH_HEADER.to_string(), fid.clone()));
            }
        }
        headers.extend(self.sign_request_headers_with_fetch(
            auth_token,
            account_id,
            "POST",
            url_path,
            body,
            fetch_id.as_deref(),
        ));
        headers
    }

    pub async fn fetch_model_catalog(
        &self,
        auth_token: &str,
        account_id: Option<&str>,
    ) -> Result<(CatalogResponse, Vec<ModelCatalogEntry>), String> {
        let path = "/api/v1/freebuff/models";
        let url = format!("{}{}", self.base_url, path);
        let mut req = self
            .http
            .get(&url)
            .bearer_auth(auth_token)
            .header("accept", "application/json")
            .header(CATALOG_PROTOCOL_HEADER, CATALOG_PROTOCOL_VERSION)
            .header(FREEBUFF_CLIENT_HEADER, FREEBUFF_CLIENT_CLI);
        for (k, v) in self.sign_request_headers_with_fetch(auth_token, account_id, "GET", path, &[], None) {
            req = req.header(k, v);
        }

        let resp = req
            .send()
            .await
            .map_err(|e| format!("Catalog fetch failed: {e}"))?;
        if !resp.status().is_success() {
            let status = resp.status();
            let text = resp.text().await.unwrap_or_default();
            if text.contains("device_key") {
                self.forget_device_key_registration(auth_token, account_id);
            }
            return Err(format!("Catalog HTTP {status}"));
        }
        let cat: CatalogResponse = resp
            .json()
            .await
            .map_err(|e| format!("Invalid catalog JSON: {e}"))?;

        let issued_at = cat.issued_at.unwrap_or_else(|| chrono::Utc::now().timestamp_millis());
        let mut map = HashMap::new();
        let mut entries = Vec::new();

        for r in &cat.rows {
            if let Some(opens_at) = r.opens_at {
                if opens_at > issued_at {
                    continue;
                }
            }
            map.insert(r.key.clone(), r.handle.clone());
            let is_free = r.free.unwrap_or(!r.premium.unwrap_or(false));
            let available = r
                .access
                .as_deref()
                .map(|a| a == "open")
                .or(r.available)
                .unwrap_or(true);
            let price_label = r
                .badges
                .first()
                .map(|b| b.label.clone())
                .or_else(|| {
                    if is_free {
                        Some("FREE".to_string())
                    } else {
                        Some("PRO".to_string())
                    }
                });
            entries.push(ModelCatalogEntry {
                id: r.key.clone(),
                label: r.display_name.clone(),
                description: r.tagline.clone().or_else(|| r.warning.clone()),
                reasoning_efforts: r.efforts.clone(),
                default_reasoning_effort: r.default_effort.clone(),
                free: is_free,
                available,
                price_label,
            });
        }

        if let Ok(mut g) = self.held_fetch_id.lock() {
            *g = cat.fetch_id.clone();
        }
        if let Ok(mut g) = self.key_to_handle.lock() {
            *g = map;
        }

        // Register device key after receiving a valid catalog (matches freebuff-device-key.ts).
        if !entries.is_empty() {
            let _ = self.ensure_device_key_registered(auth_token, account_id).await;
        }

        Ok((cat, entries))
    }

    pub async fn start_session(
        &self,
        auth_token: &str,
        account_id: Option<&str>,
        model_key_or_id: &str,
        instance_id: &str,
    ) -> Result<FreebuffSessionInfo, String> {
        let first = self
            .post_session_once(auth_token, account_id, model_key_or_id, instance_id)
            .await;
        match first {
            Err(ref e) if e.contains(CATALOG_STALE_ERROR) => {
                // Single catalog refresh retry with the new handle for the same key.
                let (_, _) = self.fetch_model_catalog(auth_token, account_id).await?;
                self.post_session_once(auth_token, account_id, model_key_or_id, instance_id)
                    .await
            }
            other => other,
        }
    }

    async fn post_session_once(
        &self,
        auth_token: &str,
        account_id: Option<&str>,
        model_key_or_id: &str,
        instance_id: &str,
    ) -> Result<FreebuffSessionInfo, String> {
        let catalog_mode = self.is_catalog_mode();
        if catalog_mode {
            let _ = self.ensure_device_key_registered(auth_token, account_id).await;
        }
        let path = FREEBUFF_SESSION_ADMISSION_PATH;
        let url = format!("{}{}", self.base_url, path);
        let wire_model = self.resolve_model_handle(model_key_or_id);
        let mut req = self
            .http
            .post(&url)
            .bearer_auth(auth_token)
            .header("accept", "application/json")
            .header(FREEBUFF_CLIENT_HEADER, FREEBUFF_CLIENT_CLI)
            .header(FREEBUFF_MULTI_SESSION_HEADER, "1")
            .header(FREEBUFF_PURCHASE_CONTINUITY_HEADER, "1")
            .header(FREEBUFF_INSTANCE_HEADER, instance_id)
            .header(FREEBUFF_WALLET_SPEND_LIMIT_HEADER, "session")
            .header(FREEBUFF_MODEL_HEADER, &wire_model);
        if let Some(attempt_id) = attempt_id_for(instance_id) {
            req = req.header(FREEBUFF_DESKTOP_ATTEMPT_HEADER, attempt_id);
        }
        if catalog_mode {
            req = req.header(CATALOG_PROTOCOL_HEADER, CATALOG_PROTOCOL_VERSION);
            let fid = self.held_fetch_id();
            if let Some(ref f) = fid {
                if !f.is_empty() {
                    req = req.header(CATALOG_FETCH_HEADER, f);
                }
            }
            for (k, v) in self.sign_request_headers_with_fetch(
                auth_token,
                account_id,
                "POST",
                path,
                &[],
                fid.as_deref(),
            ) {
                req = req.header(k, v);
            }
        }
        let resp = req
            .send()
            .await
            .map_err(|e| format!("Session admission POST failed: {e}"))?;
        let status = resp.status();
        let text = resp.text().await.unwrap_or_default();
        if status.as_u16() == 409 && text.contains(CATALOG_STALE_ERROR) {
            return Err(format!("409 {CATALOG_STALE_ERROR}: {text}"));
        }
        if matches!(status.as_u16(), 403 | 409 | 429) {
            if let Ok(val) = serde_json::from_str::<Value>(&text) {
                if val.get("status").and_then(|v| v.as_str()).is_some() {
                    let mut info = parse_session_info(&val);
                    info.slot_active = false;
                    return Ok(info);
                }
            }
        }
        if !status.is_success() {
            if text.contains("device_key") {
                self.forget_device_key_registration(auth_token, account_id);
            }
            return Err(format!("Session HTTP {status}: {text}"));
        }
        let val: Value = serde_json::from_str(&text).unwrap_or_default();
        let mut info = parse_session_info(&val);
        if info.instance_id.is_none() {
            info.instance_id = Some(instance_id.to_string());
        }
        Ok(info)
    }

    pub async fn get_session(
        &self,
        auth_token: &str,
        account_id: Option<&str>,
        instance_id: Option<&str>,
    ) -> Result<FreebuffSessionInfo, String> {
        let path = FREEBUFF_SESSION_PATH;
        let url = format!("{}{}", self.base_url, path);
        let catalog_mode = self.is_catalog_mode();
        let mut req = self
            .http
            .get(&url)
            .bearer_auth(auth_token)
            .header("accept", "application/json")
            .header(FREEBUFF_CLIENT_HEADER, FREEBUFF_CLIENT_CLI)
            .header(FREEBUFF_MULTI_SESSION_HEADER, "1")
            .header(FREEBUFF_PURCHASE_CONTINUITY_HEADER, "1");
        if let Some(inst) = instance_id {
            req = req
                .header(FREEBUFF_INSTANCE_HEADER, inst)
                .header(FREEBUFF_HEARTBEAT_HEADER, "1")
                .header(FREEBUFF_INCLUDE_UNUSED_RATE_LIMITS_HEADER, "1");
        }
        if catalog_mode {
            req = req.header(CATALOG_PROTOCOL_HEADER, CATALOG_PROTOCOL_VERSION);
            let fid = self.held_fetch_id();
            if let Some(ref f) = fid {
                if !f.is_empty() {
                    req = req.header(CATALOG_FETCH_HEADER, f);
                }
            }
            for (k, v) in self.sign_request_headers_with_fetch(
                auth_token,
                account_id,
                "GET",
                path,
                &[],
                fid.as_deref(),
            ) {
                req = req.header(k, v);
            }
        }
        let resp = req
            .send()
            .await
            .map_err(|e| format!("Session GET failed: {e}"))?;
        if resp.status().as_u16() == 404 {
            return Ok(FreebuffSessionInfo {
                status: Some("none".to_string()),
                slot_active: false,
                ..Default::default()
            });
        }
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
        instance_id: Option<&str>,
    ) -> Result<(), String> {
        let is_cli_attempt = instance_id
            .and_then(attempt_id_for)
            .is_some();
        let path = if is_cli_attempt {
            "/api/v1/freebuff/session/attempt"
        } else {
            FREEBUFF_SESSION_PATH
        };
        let url = format!("{}{}", self.base_url, path);
        let mut req = self
            .http
            .delete(&url)
            .bearer_auth(auth_token)
            .header(FREEBUFF_CLIENT_HEADER, FREEBUFF_CLIENT_CLI)
            .header(FREEBUFF_MULTI_SESSION_HEADER, "1")
            .header(FREEBUFF_PURCHASE_CONTINUITY_HEADER, "1");
        if let Some(inst) = instance_id {
            req = req.header(FREEBUFF_INSTANCE_HEADER, inst);
            if let Some(attempt_id) = attempt_id_for(inst) {
                req = req.header(FREEBUFF_DESKTOP_ATTEMPT_HEADER, attempt_id);
            }
        }
        if self.is_catalog_mode() {
            req = req.header(CATALOG_PROTOCOL_HEADER, CATALOG_PROTOCOL_VERSION);
            let fid = self.held_fetch_id();
            if let Some(ref f) = fid {
                if !f.is_empty() {
                    req = req.header(CATALOG_FETCH_HEADER, f);
                }
            }
            for (k, v) in self.sign_request_headers_with_fetch(
                auth_token,
                account_id,
                "DELETE",
                path,
                &[],
                fid.as_deref(),
            ) {
                req = req.header(k, v);
            }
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
            .and_then(|v| v.as_str().map(String::from).or_else(|| v.as_i64().map(|n| n.to_string()))),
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

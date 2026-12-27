use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use ed25519_dalek::pkcs8::{DecodePrivateKey, EncodePrivateKey};
use ed25519_dalek::{Signer, SigningKey};
use rand::rngs::OsRng;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::config::write_private_file_atomic;

pub const DEVICE_KEY_HEADER: &str = "x-freebuff-device-key";
pub const DEVICE_TIMESTAMP_HEADER: &str = "x-freebuff-device-ts";
pub const DEVICE_SIGNATURE_HEADER: &str = "x-freebuff-device-sig";
pub const CATALOG_FETCH_HEADER: &str = "x-freebuff-catalog-fetch";

/// Disk schema matching `common/src/util/freebuff-device-signing.ts`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeviceKeyRecord {
    pub version: u8,
    /// base64url of raw 32-byte Ed25519 public key.
    pub public_key: String,
    /// base64url of PKCS#8 DER private key.
    pub private_key: String,
    /// Server key id per `<apiHost>|<accountScope>`.
    #[serde(default)]
    pub registrations: HashMap<String, String>,
}

pub fn device_key_path(config_root: &Path) -> PathBuf {
    config_root.join("device-key.json")
}

/// Build the exact UTF-8 payload signed by Ed25519 (`freebuff-device-v1`).
pub fn signature_payload(
    method: &str,
    path: &str,
    timestamp_ms: u64,
    body_sha256_hex: &str,
    fetch_id: Option<&str>,
) -> String {
    [
        "freebuff-device-v1",
        &method.to_ascii_uppercase(),
        path,
        &timestamp_ms.to_string(),
        body_sha256_hex,
        fetch_id.unwrap_or(""),
    ]
    .join("\n")
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut out = String::with_capacity(64);
    for b in digest {
        out.push_str(&format!("{b:02x}"));
    }
    out
}

pub fn registration_scope(api_host: &str, account_id: Option<&str>, token: &str) -> String {
    let acct = if let Some(id) = account_id.filter(|s| !s.is_empty()) {
        format!("id:{id}")
    } else {
        format!("tok:{}", &sha256_hex(token.as_bytes())[..16])
    };
    format!("{api_host}|{acct}")
}

pub struct DeviceSigner {
    file_path: PathBuf,
    record: DeviceKeyRecord,
    signing_key: SigningKey,
}

impl DeviceSigner {
    pub fn load_or_create(config_root: &Path) -> Result<Self, String> {
        let file_path = device_key_path(config_root);
        if let Ok(raw) = fs::read_to_string(&file_path) {
            if let Ok(record) = serde_json::from_str::<DeviceKeyRecord>(&raw) {
                if record.version == 1 {
                    if let Ok(der) = URL_SAFE_NO_PAD.decode(&record.private_key) {
                        if let Ok(signing_key) = SigningKey::from_pkcs8_der(&der) {
                            return Ok(Self {
                                file_path,
                                record,
                                signing_key,
                            });
                        }
                    }
                }
            }
        }

        let signing_key = SigningKey::generate(&mut OsRng);
        let pub_b64 = URL_SAFE_NO_PAD.encode(signing_key.verifying_key().to_bytes());
        let pkcs8 = signing_key
            .to_pkcs8_der()
            .map_err(|e| format!("Failed to encode Ed25519 PKCS#8 key: {e}"))?;
        let priv_b64 = URL_SAFE_NO_PAD.encode(pkcs8.as_bytes());
        let record = DeviceKeyRecord {
            version: 1,
            public_key: pub_b64,
            private_key: priv_b64,
            registrations: HashMap::new(),
        };
        let signer = Self {
            file_path,
            record,
            signing_key,
        };
        signer.save()?;
        Ok(signer)
    }

    pub fn public_key_b64(&self) -> &str {
        &self.record.public_key
    }

    pub fn key_id_for(&self, scope: &str) -> Option<&str> {
        self.record.registrations.get(scope).map(String::as_str)
    }

    pub fn record_registration(&mut self, scope: String, key_id: String) -> Result<(), String> {
        self.record.registrations.insert(scope, key_id);
        self.save()
    }

    pub fn forget_registration(&mut self, scope: &str) -> Result<(), String> {
        if self.record.registrations.remove(scope).is_some() {
            self.save()?;
        }
        Ok(())
    }

    fn save(&self) -> Result<(), String> {
        let bytes = serde_json::to_vec(&self.record).map_err(|e| e.to_string())?;
        write_private_file_atomic(&self.file_path, &bytes)
    }

    /// Sign a request and return the `x-freebuff-device-*` headers (plus optional fetch header).
    pub fn sign_headers(
        &self,
        key_id: &str,
        method: &str,
        url_path: &str,
        body: &[u8],
        fetch_id: Option<&str>,
    ) -> Vec<(String, String)> {
        let ts_ms = chrono::Utc::now().timestamp_millis().max(0) as u64;
        let digest = sha256_hex(body);
        let payload = signature_payload(method, url_path, ts_ms, &digest, fetch_id);
        let sig = self.signing_key.sign(payload.as_bytes());
        let sig_b64 = URL_SAFE_NO_PAD.encode(sig.to_bytes());

        let mut headers = vec![
            (DEVICE_KEY_HEADER.to_string(), key_id.to_string()),
            (DEVICE_TIMESTAMP_HEADER.to_string(), ts_ms.to_string()),
            (DEVICE_SIGNATURE_HEADER.to_string(), sig_b64),
        ];
        if let Some(fid) = fetch_id.filter(|s| !s.is_empty()) {
            headers.push((CATALOG_FETCH_HEADER.to_string(), fid.to_string()));
        }
        headers
    }

    pub fn verifying_key(&self) -> ed25519_dalek::VerifyingKey {
        self.signing_key.verifying_key()
    }
}

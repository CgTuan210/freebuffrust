pub mod byok;
pub mod client;
pub mod config;
pub mod credentials;
pub mod device_key;
pub mod history;

pub use byok::{
    format_byok_summary, load_connections, save_connections, validate_env_ref, ByokConnection,
    OPENROUTER_DEFAULT_BASE_URL,
};
pub use client::{
    fallback_models, CatalogResponse, CatalogRow, FreebuffCloudClient, FreebuffSessionInfo,
    LoginCodeResponse, DEFAULT_API_BASE_URL,
};
pub use config::{
    byok_dir, config_dir, ensure_private_dir, load_recent_projects, load_settings,
    project_data_dir, save_recent_project, save_settings, should_show_project_picker,
    write_private_file_atomic, Settings, StoredByokSelection,
};
pub use credentials::{clear_credentials, load_credentials, save_credentials, StoredUser};
pub use device_key::{
    device_key_path, registration_scope, sha256_hex, signature_payload, DeviceSigner,
};
pub use history::{delete_chat, list_history, load_chat, save_chat};

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::PathBuf;
    use std::sync::{Arc, Mutex};
    use std::time::{SystemTime, UNIX_EPOCH};

    use base64::engine::general_purpose::URL_SAFE_NO_PAD;
    use base64::Engine;
    use ed25519_dalek::{Signature, Verifier};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    fn tmp_dir(name: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let d = std::env::temp_dir().join(format!("freebuff_session_{name}_{nanos}"));
        fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn credentials_settings_byok_and_history_roundtrip() {
        let root = tmp_dir("store");
        let user = StoredUser {
            id: Some("u1".into()),
            name: None,
            email: "dev@example.com".into(),
            auth_token: Some("tok-123".into()),
            token_store: None,
            fingerprint_id: None,
            fingerprint_hash: None,
            credits: Some(42.5),
        };
        save_credentials(&root, &user).unwrap();
        let loaded = load_credentials(&root).unwrap();
        assert_eq!(loaded.email, "dev@example.com");
        assert_eq!(loaded.auth_token.as_deref(), Some("tok-123"));
        assert_eq!(loaded.to_user_info().name, "");

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(root.join("credentials.json"))
                .unwrap()
                .permissions()
                .mode()
                & 0o777;
            assert_eq!(mode, 0o600);
        }

        assert!(validate_env_ref("env:OPENROUTER_API_KEY").is_ok());
        assert!(validate_env_ref("sk-live-raw-key").is_err());

        let proj_data = project_data_dir(&root, &root);
        let msg = freebuff_protocol::ChatMessage {
            id: "m1".into(),
            variant: freebuff_protocol::ChatVariant::User,
            content: "Xin chào Freebuff Rust".into(),
            blocks: Vec::new(),
            timestamp: String::new(),
            parent_id: None,
            agent: None,
            is_completion: false,
            is_complete: true,
            credits: None,
            user_error: None,
            attachments: Vec::new(),
            followups: Vec::new(),
        };
        save_chat(&proj_data, "chat-1", Some("Greeting"), &[msg]).unwrap();
        let list = list_history(&proj_data, 20);
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].title.as_deref(), Some("Greeting"));
        let (msgs, title) = load_chat(&proj_data, "chat-1").unwrap();
        assert_eq!(msgs.len(), 1);
        assert_eq!(title.as_deref(), Some("Greeting"));
        delete_chat(&proj_data, "chat-1").unwrap();
        assert!(list_history(&proj_data, 20).is_empty());

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn device_key_ed25519_signature_verifies_exact_payload() {
        let root = tmp_dir("devkey");
        let signer = DeviceSigner::load_or_create(&root).unwrap();
        let body = br#"{"hello":"world"}"#;
        let headers = signer.sign_headers("key-1", "POST", "/api/v1/freebuff/session", body, Some("f-99"));
        let ts = headers
            .iter()
            .find(|(k, _)| k == "x-freebuff-device-ts")
            .unwrap()
            .1
            .parse::<u64>()
            .unwrap();
        let sig_b64 = &headers
            .iter()
            .find(|(k, _)| k == "x-freebuff-device-sig")
            .unwrap()
            .1;
        let sig_bytes: [u8; 64] = URL_SAFE_NO_PAD
            .decode(sig_b64)
            .unwrap()
            .try_into()
            .unwrap();
        let sig = Signature::from_bytes(&sig_bytes);
        let payload = signature_payload(
            "POST",
            "/api/v1/freebuff/session",
            ts,
            &sha256_hex(body),
            Some("f-99"),
        );
        assert!(signer.verifying_key().verify(payload.as_bytes(), &sig).is_ok());

        // Reload reuses exact same key pair.
        let reloaded = DeviceSigner::load_or_create(&root).unwrap();
        assert_eq!(reloaded.public_key_b64(), signer.public_key_b64());
        let _ = fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn cloud_client_handles_device_registration_catalog_and_stale_retry() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let stale_once = Arc::new(Mutex::new(false));
        let stale_flag = Arc::clone(&stale_once);

        tokio::spawn(async move {
            loop {
                let Ok((mut sock, _)) = listener.accept().await else {
                    break;
                };
                let stale_flag = Arc::clone(&stale_flag);
                tokio::spawn(async move {
                    let mut buf = vec![0u8; 4096];
                    let n = sock.read(&mut buf).await.unwrap_or(0);
                    if n == 0 {
                        return;
                    }
                    let req = String::from_utf8_lossy(&buf[..n]);
                    let first_line = req.lines().next().unwrap_or("");
                    let (status, body) = if first_line.starts_with("POST /api/v1/freebuff/device-keys") {
                        ("200 OK", r#"{"keyId":"dk-1"}"#)
                    } else if first_line.starts_with("GET /api/v1/freebuff/models") {
                        (
                            "200 OK",
                            r#"{"fetchId":"fetch-1","models":[{"key":"flash","handle":"fbm1.new","displayName":"Flash","tagline":"Fast","free":true,"available":true}]}"#,
                        )
                    } else if first_line.starts_with("POST /api/v1/freebuff/session") {
                        let mut g = stale_flag.lock().unwrap();
                        if !*g {
                            *g = true;
                            ("409 Conflict", r#"{"error":"freebuff_catalog_stale"}"#)
                        } else {
                            ("200 OK", r#"{"status":"active","model":"fbm1.new","instanceId":"inst-1"}"#)
                        }
                    } else {
                        ("404 Not Found", r#"{"error":"not found"}"#)
                    };
                    let resp = format!(
                        "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    );
                    let _ = sock.write_all(resp.as_bytes()).await;
                });
            }
        });

        let root = tmp_dir("cloud");
        let signer = Arc::new(Mutex::new(DeviceSigner::load_or_create(&root).unwrap()));
        let client = FreebuffCloudClient::new(format!("http://{addr}"), Some(signer)).unwrap();
        let (cat, entries) = client.fetch_model_catalog("tok-abc", Some("u1")).await.unwrap();
        assert_eq!(cat.fetch_id.as_deref(), Some("fetch-1"));
        assert_eq!(entries[0].id, "fbm1.new");

        let info = client
            .start_session("tok-abc", Some("u1"), "fbm1.old")
            .await
            .unwrap();
        assert!(info.slot_active);
        assert_eq!(info.active_model.as_deref(), Some("fbm1.new"));
        assert_eq!(info.instance_id.as_deref(), Some("inst-1"));

        let _ = fs::remove_dir_all(&root);
    }
}

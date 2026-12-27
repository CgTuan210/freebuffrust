pub mod edit;
pub mod read_files;
pub mod search;
pub mod security;
pub mod terminal;

use std::path::PathBuf;
use std::sync::Arc;

use freebuff_codemap::{get_file_token_scores, ParseCache};
use serde_json::{json, Value};

pub use read_files::ReadFilesInput;
pub use security::{is_sensitive_file, resolve_project_path, scrub_byok_env, truncate_utf8};

/// Native Rust executor for Freebuff client tools, shared by both Phase 2 reverse-RPC bridge
/// and Phase 3 standalone runtime.
#[derive(Debug, Clone)]
pub struct ToolExecutor {
    pub project_root: PathBuf,
    pub max_threads: usize,
    pub codemap_cache: Arc<ParseCache>,
    pub extra_scrub_secrets: Vec<String>,
}

impl ToolExecutor {
    pub fn new(project_root: PathBuf, max_threads: usize) -> Self {
        Self {
            project_root,
            max_threads: max_threads.clamp(1, 4),
            codemap_cache: Arc::new(ParseCache::new()),
            extra_scrub_secrets: Vec::new(),
        }
    }

    pub fn with_project_root(&mut self, root: PathBuf) {
        if self.project_root != root {
            self.project_root = root;
            self.codemap_cache.clear();
        }
    }

    pub async fn execute(&self, tool_name: &str, input: Value) -> Result<Value, String> {
        match tool_name {
            "read_files" => {
                let parsed: ReadFilesInput = serde_json::from_value(input)
                    .map_err(|e| format!("Invalid read_files input: {e}"))?;
                let root = self.project_root.clone();
                let map = tokio::task::spawn_blocking(move || read_files::read_files_map(&root, &parsed))
                    .await
                    .map_err(|e| format!("read_files join error: {e}"))?;
                serde_json::to_value(map).map_err(|e| e.to_string())
            }
            "read_files_formatted" => {
                let parsed: ReadFilesInput = serde_json::from_value(input)
                    .map_err(|e| format!("Invalid read_files input: {e}"))?;
                let root = self.project_root.clone();
                let items =
                    tokio::task::spawn_blocking(move || read_files::format_read_files_json(&root, &parsed))
                        .await
                        .map_err(|e| format!("read_files join error: {e}"))?;
                Ok(Value::Array(items))
            }
            "write_file" => {
                let root = self.project_root.clone();
                tokio::task::spawn_blocking(move || edit::execute_write_file(&root, &input))
                    .await
                    .map_err(|e| format!("write_file join error: {e}"))?
            }
            "str_replace" => {
                let root = self.project_root.clone();
                tokio::task::spawn_blocking(move || edit::execute_str_replace(&root, &input))
                    .await
                    .map_err(|e| format!("str_replace join error: {e}"))?
            }
            "change_file" => {
                let root = self.project_root.clone();
                tokio::task::spawn_blocking(move || edit::execute_change_file(&root, &input))
                    .await
                    .map_err(|e| format!("change_file join error: {e}"))?
            }
            "apply_patch" => {
                let root = self.project_root.clone();
                tokio::task::spawn_blocking(move || edit::execute_apply_patch(&root, &input))
                    .await
                    .map_err(|e| format!("apply_patch join error: {e}"))?
            }
            "code_search" => {
                let root = self.project_root.clone();
                tokio::task::spawn_blocking(move || search::execute_code_search(&root, &input))
                    .await
                    .map_err(|e| format!("code_search join error: {e}"))?
            }
            "glob" => {
                let root = self.project_root.clone();
                tokio::task::spawn_blocking(move || search::execute_glob(&root, &input))
                    .await
                    .map_err(|e| format!("glob join error: {e}"))?
            }
            "list_directory" => {
                let root = self.project_root.clone();
                tokio::task::spawn_blocking(move || search::execute_list_directory(&root, &input))
                    .await
                    .map_err(|e| format!("list_directory join error: {e}"))?
            }
            "run_terminal_command" => {
                terminal::execute_terminal_command(
                    &self.project_root,
                    &input,
                    &self.extra_scrub_secrets,
                )
                .await
            }
            "code_map" => {
                let files: Vec<String> = input
                    .get("files")
                    .and_then(|v| v.as_array())
                    .map(|arr| {
                        arr.iter()
                            .filter_map(|v| v.as_str().map(String::from))
                            .collect()
                    })
                    .unwrap_or_default();
                let root = self.project_root.clone();
                let max_threads = self.max_threads;
                let cache = Arc::clone(&self.codemap_cache);
                let data = tokio::task::spawn_blocking(move || {
                    get_file_token_scores(&root, &files, max_threads, Some(&cache))
                })
                .await
                .map_err(|e| format!("code_map join error: {e}"))?;
                Ok(json!(data))
            }
            other => Err(format!("Unsupported native tool: {other}")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::Path;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_project(name: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("freebuff_tools_{name}_{nanos}"));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn security_blocks_traversal_and_sensitive_files() {
        let root = temp_project("sec");
        assert!(resolve_project_path(&root, "../etc/passwd").is_err());
        assert!(resolve_project_path(&root, "src/ok.rs").is_ok());
        assert!(is_sensitive_file(Path::new(".env")));
        assert!(is_sensitive_file(Path::new(".env.local")));
        assert!(!is_sensitive_file(Path::new(".env.example")));
        assert!(!is_sensitive_file(Path::new(".env.sample")));
        assert!(!is_sensitive_file(Path::new(".env.template")));
        assert!(is_sensitive_file(Path::new("id_ed25519")));
        assert!(!is_sensitive_file(Path::new("id_ed25519.pub")));
        assert!(is_sensitive_file(Path::new("device-key.json")));
        assert!(is_sensitive_file(Path::new("credentials.json")));

        let scrubbed = scrub_byok_env(
            vec![
                ("OPENAI_API_KEY".to_string(), "sk-secret".to_string()),
                ("CUSTOM_VAR".to_string(), "my-secret-val".to_string()),
                ("SAFE_VAR".to_string(), "hello".to_string()),
            ],
            &["my-secret-val".to_string()],
        );
        assert!(!scrubbed.contains_key("OPENAI_API_KEY"));
        assert!(!scrubbed.contains_key("CUSTOM_VAR"));
        assert_eq!(scrubbed.get("SAFE_VAR").map(String::as_str), Some("hello"));
        let _ = fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn read_files_edit_patch_and_search_work() {
        let root = temp_project("ops");
        fs::create_dir_all(root.join(".agents")).unwrap();
        fs::write(root.join(".env"), "SECRET=123").unwrap();
        fs::write(root.join(".env.example"), "SECRET=changeme").unwrap();
        fs::write(root.join(".agents/info.md"), "needle_in_agents\n").unwrap();
        fs::write(root.join("binary.bin"), [0u8, 1, 2, 3, 4]).unwrap();
        fs::write(
            root.join("hello.rs"),
            "fn main() {\n    println!(\"xin chào thế giới\");\n}\n",
        )
        .unwrap();

        let exec = ToolExecutor::new(root.clone(), 1);

        let read_res = exec
            .execute(
                "read_files",
                json!({
                    "filePaths": ["hello.rs", ".env", ".env.example", "binary.bin", "missing.rs"],
                    "fileWindows": { "hello.rs": [{ "startLine": 2, "endLine": 2 }] }
                }),
            )
            .await
            .unwrap();
        assert!(read_res["hello.rs"].as_str().unwrap().contains("xin chào"));
        assert!(read_res[".env"].as_str().unwrap().contains("sensitive"));
        assert_eq!(read_res[".env.example"].as_str(), Some("SECRET=changeme"));
        assert!(read_res["binary.bin"].as_str().unwrap().contains("binary"));
        assert!(read_res["missing.rs"].is_null());

        let search_res = exec
            .execute(
                "code_search",
                json!({ "pattern": "needle_in_agents", "flags": "-F" }),
            )
            .await
            .unwrap();
        assert!(search_res["stdout"].as_str().unwrap().contains(".agents/info.md"));

        assert!(exec
            .execute("code_search", json!({ "pattern": "x", "flags": "--pre cat" }))
            .await
            .is_err());

        exec.execute(
            "str_replace",
            json!({
                "path": "hello.rs",
                "old_str": "xin chào thế giới",
                "new_str": "hello world"
            }),
        )
        .await
        .unwrap();
        assert!(fs::read_to_string(root.join("hello.rs"))
            .unwrap()
            .contains("hello world"));

        let patch = "```diff\n*** Begin Patch\n*** Add File: added.txt\n+one\n+two\n*** Update File: hello.rs\n@@\n fn main() {\n-    println!(\"hello world\");\n+    println!(\"patched\");\n }\n*** End Patch\n```";
        exec.execute("apply_patch", json!({ "patch": patch }))
            .await
            .unwrap();
        assert_eq!(fs::read_to_string(root.join("added.txt")).unwrap(), "one\ntwo\n");
        assert!(fs::read_to_string(root.join("hello.rs"))
            .unwrap()
            .contains("patched"));

        let _ = fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn terminal_scrubs_secrets_and_enforces_timeout() {
        let root = temp_project("term");
        let mut exec = ToolExecutor::new(root.clone(), 1);
        exec.extra_scrub_secrets.push("topsecret-value-123".to_string());

        let res = exec
            .execute(
                "run_terminal_command",
                json!({ "command": "echo hi; echo topsecret-value-123" }),
            )
            .await
            .unwrap();
        assert_eq!(res["exitCode"], 0);
        let stdout = res["stdout"].as_str().unwrap();
        assert!(stdout.contains("hi"));
        assert!(!stdout.contains("topsecret-value-123"));
        assert!(stdout.contains("[REDACTED]"));

        let to = exec
            .execute(
                "run_terminal_command",
                json!({ "command": "sleep 5", "timeout_seconds": 1 }),
            )
            .await
            .unwrap();
        assert_eq!(to["timedOut"], true);

        let _ = fs::remove_dir_all(&root);
    }
}

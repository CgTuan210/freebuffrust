use std::collections::HashMap;
use std::fs;
use std::path::Path;
use std::process::Stdio;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use freebuff_llm::LlmToolDef;
use freebuff_tools::scrub_byok_env;
use serde::Deserialize;
use serde_json::{json, Value};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, ChildStdin, ChildStdout, Command};

const MCP_TIMEOUT_SECS: u64 = 15;

#[derive(Debug, Clone, Deserialize)]
struct McpConfigFile {
    #[serde(default, rename = "mcpServers")]
    mcp_servers: HashMap<String, McpServerConfig>,
}

#[derive(Debug, Clone, Deserialize)]
struct McpServerConfig {
    command: String,
    #[serde(default)]
    args: Vec<String>,
    #[serde(default)]
    env: HashMap<String, String>,
}

struct McpConnection {
    name: String,
    child: Child,
    stdin: ChildStdin,
    stdout: BufReader<ChildStdout>,
    next_id: AtomicU64,
    tool_names: Vec<String>,
}

impl McpConnection {
    async fn rpc_call(&mut self, method: &str, params: Value) -> Result<Value, String> {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let payload = json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": method,
            "params": params,
        });
        let mut line = serde_json::to_string(&payload).map_err(|e| e.to_string())?;
        line.push('\n');
        self.stdin
            .write_all(line.as_bytes())
            .await
            .map_err(|e| format!("MCP `{}` write failed: {e}", self.name))?;
        self.stdin
            .flush()
            .await
            .map_err(|e| format!("MCP `{}` flush failed: {e}", self.name))?;

        let read_fut = async {
            let mut buf = String::new();
            loop {
                buf.clear();
                let n = self
                    .stdout
                    .read_line(&mut buf)
                    .await
                    .map_err(|e| format!("MCP `{}` read failed: {e}", self.name))?;
                if n == 0 {
                    return Err(format!("MCP `{}` closed stdout unexpectedly", self.name));
                }
                let trimmed = buf.trim();
                if trimmed.is_empty() {
                    continue;
                }
                let Ok(val) = serde_json::from_str::<Value>(trimmed) else {
                    continue;
                };
                if val.get("id").and_then(|v| v.as_u64()) == Some(id) {
                    if let Some(err) = val.get("error") {
                        return Err(format!("MCP `{}` error: {err}", self.name));
                    }
                    return Ok(val.get("result").cloned().unwrap_or(Value::Null));
                }
            }
        };

        tokio::time::timeout(Duration::from_secs(MCP_TIMEOUT_SECS), read_fut)
            .await
            .map_err(|_| format!("MCP `{}` call `{method}` timed out", self.name))?
    }

    async fn notify(&mut self, method: &str, params: Value) -> Result<(), String> {
        let payload = json!({
            "jsonrpc": "2.0",
            "method": method,
            "params": params,
        });
        let mut line = serde_json::to_string(&payload).map_err(|e| e.to_string())?;
        line.push('\n');
        self.stdin
            .write_all(line.as_bytes())
            .await
            .map_err(|e| format!("MCP `{}` notify failed: {e}", self.name))?;
        let _ = self.stdin.flush().await;
        Ok(())
    }

    async fn shutdown(&mut self) {
        let _ = self.child.kill().await;
        let _ = self.child.wait().await;
    }
}

/// Manages stdio JSON-RPC 2.0 MCP servers configured in `.mcp.json` or `.freebuff/mcp.json`.
#[derive(Default)]
pub struct McpManager {
    connections: HashMap<String, McpConnection>,
    tools: Vec<LlmToolDef>,
    tool_routes: HashMap<String, (String, String)>, // exposed_name -> (server_name, raw_tool_name)
    last_errors: Vec<String>,
}

impl McpManager {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn tool_defs(&self) -> &[LlmToolDef] {
        &self.tools
    }

    pub fn server_names(&self) -> Vec<String> {
        let mut names: Vec<String> = self.connections.keys().cloned().collect();
        names.sort();
        names
    }

    pub fn status_summary(&self) -> String {
        if self.connections.is_empty() && self.last_errors.is_empty() {
            return "none configured".to_string();
        }
        let mut parts = Vec::new();
        for name in self.server_names() {
            if let Some(conn) = self.connections.get(&name) {
                parts.push(format!("{name} ({} tools)", conn.tool_names.len()));
            }
        }
        if !self.last_errors.is_empty() {
            parts.push(format!("errors: {}", self.last_errors.join("; ")));
        }
        parts.join(", ")
    }

    pub async fn connect_all(&mut self, project_root: &Path, extra_secrets: &[String]) {
        self.shutdown().await;
        self.last_errors.clear();

        let configs = load_mcp_configs(project_root);
        for (name, cfg) in configs {
            match spawn_and_handshake(&name, &cfg, project_root, extra_secrets).await {
                Ok((conn, defs)) => {
                    for (raw_name, def) in defs {
                        let exposed = def.name.clone();
                        self.tool_routes
                            .insert(exposed, (name.clone(), raw_name));
                        self.tools.push(def);
                    }
                    self.connections.insert(name, conn);
                }
                Err(err) => {
                    tracing::warn!("{err}");
                    self.last_errors.push(err);
                }
            }
        }
    }

    pub fn is_mcp_tool(&self, tool_name: &str) -> bool {
        self.tool_routes.contains_key(tool_name)
    }

    pub async fn call_tool(&mut self, exposed_name: &str, args: Value) -> Result<Value, String> {
        let (server_name, raw_name) = self
            .tool_routes
            .get(exposed_name)
            .cloned()
            .ok_or_else(|| format!("Unknown MCP tool: {exposed_name}"))?;
        let conn = self
            .connections
            .get_mut(&server_name)
            .ok_or_else(|| format!("MCP server `{server_name}` is not connected"))?;
        conn.rpc_call(
            "tools/call",
            json!({
                "name": raw_name,
                "arguments": args,
            }),
        )
        .await
    }

    pub async fn shutdown(&mut self) {
        self.tools.clear();
        self.tool_routes.clear();
        for (_, mut conn) in self.connections.drain() {
            conn.shutdown().await;
        }
    }
}

impl Drop for McpManager {
    fn drop(&mut self) {
        for (_, mut conn) in self.connections.drain() {
            let _ = conn.child.start_kill();
        }
    }
}

fn load_mcp_configs(project_root: &Path) -> Vec<(String, McpServerConfig)> {
    let mut merged = HashMap::new();
    for rel in [".mcp.json", ".freebuff/mcp.json"] {
        let path = project_root.join(rel);
        let Ok(raw) = fs::read_to_string(&path) else {
            continue;
        };
        if let Ok(parsed) = serde_json::from_str::<McpConfigFile>(&raw) {
            for (k, v) in parsed.mcp_servers {
                merged.insert(k, v);
            }
        }
    }
    let mut out: Vec<(String, McpServerConfig)> = merged.into_iter().collect();
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out
}

async fn spawn_and_handshake(
    name: &str,
    cfg: &McpServerConfig,
    project_root: &Path,
    extra_secrets: &[String],
) -> Result<(McpConnection, Vec<(String, LlmToolDef)>), String> {
    let mut base_env: HashMap<String, String> = scrub_byok_env(std::env::vars(), extra_secrets);
    for (k, v) in &cfg.env {
        base_env.insert(k.clone(), v.clone());
    }

    let mut cmd = Command::new(&cfg.command);
    cmd.args(&cfg.args)
        .current_dir(project_root)
        .env_clear()
        .envs(base_env)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true);

    let mut child = cmd
        .spawn()
        .map_err(|e| format!("Failed to spawn MCP server `{name}` ({}): {e}", cfg.command))?;
    let stdin = child
        .stdin
        .take()
        .ok_or_else(|| format!("MCP `{name}` stdin unavailable"))?;
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| format!("MCP `{name}` stdout unavailable"))?;

    let mut conn = McpConnection {
        name: name.to_string(),
        child,
        stdin,
        stdout: BufReader::new(stdout),
        next_id: AtomicU64::new(1),
        tool_names: Vec::new(),
    };

    let init_res = conn
        .rpc_call(
            "initialize",
            json!({
                "protocolVersion": "2024-11-05",
                "capabilities": {},
                "clientInfo": { "name": "freebuff-desktop-rs", "version": "0.1.0" }
            }),
        )
        .await;
    if let Err(e) = init_res {
        conn.shutdown().await;
        return Err(e);
    }

    let _ = conn.notify("notifications/initialized", json!({})).await;

    let list_res = conn.rpc_call("tools/list", json!({})).await;
    let Ok(list_val) = list_res else {
        let err = list_res.err().unwrap_or_default();
        conn.shutdown().await;
        return Err(err);
    };

    let mut defs = Vec::new();
    if let Some(arr) = list_val.get("tools").and_then(|v| v.as_array()) {
        for tool in arr {
            let Some(raw_name) = tool.get("name").and_then(|v| v.as_str()) else {
                continue;
            };
            let desc = tool
                .get("description")
                .and_then(|v| v.as_str())
                .unwrap_or("MCP tool")
                .to_string();
            let schema = tool
                .get("inputSchema")
                .cloned()
                .unwrap_or_else(|| json!({ "type": "object" }));
            let exposed = format!("mcp__{name}__{raw_name}");
            conn.tool_names.push(exposed.clone());
            defs.push((
                raw_name.to_string(),
                LlmToolDef {
                    name: exposed,
                    description: format!("[MCP:{name}] {desc}"),
                    parameters: schema,
                },
            ));
        }
    }

    Ok((conn, defs))
}

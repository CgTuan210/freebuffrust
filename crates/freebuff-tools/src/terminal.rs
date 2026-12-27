use std::path::Path;
use std::process::Stdio;
use std::time::Duration;

use serde_json::{json, Value};
use tokio::io::AsyncReadExt;
use tokio::process::Command;

use crate::security::{redact_secrets, resolve_project_path, scrub_byok_env, truncate_utf8};

pub const MAX_TERMINAL_OUTPUT_BYTES: usize = 32 * 1024;
pub const DEFAULT_TIMEOUT_SECS: u64 = 60;

/// Execute a shell command with timeout, BYOK secret scrubbing, and UTF-8-safe output capping.
pub async fn execute_terminal_command(
    project_root: &Path,
    input: &Value,
    extra_secrets: &[String],
) -> Result<Value, String> {
    let command_str = input
        .get("command")
        .and_then(|v| v.as_str())
        .ok_or("run_terminal_command requires string field `command`")?;
    let cwd = if let Some(rel) = input.get("cwd").and_then(|v| v.as_str()) {
        resolve_project_path(project_root, rel)?
    } else {
        project_root.to_path_buf()
    };
    let timeout_secs = input
        .get("timeout_seconds")
        .or_else(|| input.get("timeoutSeconds"))
        .and_then(|v| v.as_u64())
        .unwrap_or(DEFAULT_TIMEOUT_SECS)
        .clamp(1, 300);

    let clean_env = scrub_byok_env(std::env::vars(), extra_secrets);

    #[cfg(unix)]
    let mut cmd = {
        let mut c = Command::new("sh");
        c.arg("-c").arg(command_str);
        c.process_group(0);
        c
    };
    #[cfg(windows)]
    let mut cmd = {
        let mut c = Command::new("cmd");
        c.arg("/C").arg(command_str);
        c
    };

    cmd.current_dir(&cwd)
        .env_clear()
        .envs(clean_env)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);

    let mut child = cmd
        .spawn()
        .map_err(|e| format!("Failed to spawn command: {e}"))?;
    let pid = child.id();

    let mut stdout_handle = child.stdout.take();
    let mut stderr_handle = child.stderr.take();

    let read_stdout = tokio::spawn(async move {
        let mut buf = Vec::new();
        if let Some(ref mut out) = stdout_handle {
            let _ = out
                .take(MAX_TERMINAL_OUTPUT_BYTES as u64 + 1)
                .read_to_end(&mut buf)
                .await;
        }
        buf
    });
    let read_stderr = tokio::spawn(async move {
        let mut buf = Vec::new();
        if let Some(ref mut err) = stderr_handle {
            let _ = err
                .take(MAX_TERMINAL_OUTPUT_BYTES as u64 + 1)
                .read_to_end(&mut buf)
                .await;
        }
        buf
    });

    let wait_res = tokio::time::timeout(Duration::from_secs(timeout_secs), child.wait()).await;
    let (exit_code, timed_out) = match wait_res {
        Ok(Ok(status)) => (status.code().unwrap_or(-1), false),
        Ok(Err(e)) => return Err(format!("Command wait failed: {e}")),
        Err(_) => {
            kill_process_tree(pid, &mut child).await;
            (-1, true)
        }
    };

    let stdout_raw = read_stdout.await.unwrap_or_default();
    let stderr_raw = read_stderr.await.unwrap_or_default();
    let stdout = cap_and_redact(&stdout_raw, extra_secrets);
    let stderr = cap_and_redact(&stderr_raw, extra_secrets);

    Ok(json!({
        "command": command_str,
        "exitCode": exit_code,
        "timedOut": timed_out,
        "stdout": stdout,
        "stderr": stderr,
    }))
}

fn cap_and_redact(bytes: &[u8], extra_secrets: &[String]) -> String {
    let text = String::from_utf8_lossy(bytes);
    let redacted = redact_secrets(&text, extra_secrets);
    if redacted.len() > MAX_TERMINAL_OUTPUT_BYTES {
        format!(
            "{}\n... [output truncated to {} bytes]",
            truncate_utf8(&redacted, MAX_TERMINAL_OUTPUT_BYTES),
            MAX_TERMINAL_OUTPUT_BYTES
        )
    } else {
        redacted
    }
}

async fn kill_process_tree(pid: Option<u32>, child: &mut tokio::process::Child) {
    #[cfg(unix)]
    if let Some(p) = pid {
        if let Ok(pgid) = i32::try_from(p) {
            if pgid > 1 {
                unsafe {
                    if pgid != libc::getpgrp() {
                        libc::killpg(pgid, libc::SIGKILL);
                    }
                }
            }
        }
    }
    let _ = child.kill().await;
    let _ = child.wait().await;
}

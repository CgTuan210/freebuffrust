use std::collections::HashMap;
use std::path::{Component, Path, PathBuf};

const SENSITIVE_EXTENSIONS: &[&str] = &[
    ".pem", ".key", ".p12", ".pfx", ".jks", ".keystore", ".crt", ".cer",
];

const SENSITIVE_BASENAMES: &[&str] = &[
    ".htpasswd",
    ".netrc",
    "credentials",
    "credentials.json",
    "device-key.json",
    ".npmrc",
    ".yarnrc",
    ".yarnrc.yml",
    "auth.json",
    ".pypirc",
    "terraform.tfvars",
    ".terraformrc",
];

const SENSITIVE_PREFIXES: &[&str] = &["id_rsa", "id_ed25519", "id_dsa", "id_ecdsa"];
const SENSITIVE_SUFFIXES: &[&str] = &["_credentials"];
const SENSITIVE_SUBSTRINGS: &[&str] = &["kubeconfig", ".tfstate"];

const ALLOWED_ENV_SUFFIXES: &[&str] = &[".example", ".sample", ".template"];

/// Truncate a UTF-8 string slice strictly at a char boundary so multi-byte text never panics.
pub fn truncate_utf8(s: &str, max_bytes: usize) -> &str {
    if s.len() <= max_bytes {
        return s;
    }
    let mut end = max_bytes;
    while end > 0 && !s.is_char_boundary(end) {
        end -= 1;
    }
    &s[..end]
}

/// Normalize path lexically without touching the filesystem.
fn normalize_lexical(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for comp in path.components() {
        match comp {
            Component::CurDir => {}
            Component::ParentDir => {
                if !out.pop() {
                    out.push(comp);
                }
            }
            other => out.push(other),
        }
    }
    out
}

/// Resolve a user/model-supplied path and verify it stays strictly within `project_root`.
pub fn resolve_project_path(project_root: &Path, input: &str) -> Result<PathBuf, String> {
    let root_canon =
        std::fs::canonicalize(project_root).unwrap_or_else(|_| normalize_lexical(project_root));
    let raw = Path::new(input);
    let candidate = if raw.is_absolute() {
        normalize_lexical(raw)
    } else {
        normalize_lexical(&root_canon.join(raw))
    };

    // Canonicalize the deepest existing ancestor to defeat symlink escapes while supporting new files.
    let mut existing = candidate.as_path();
    let mut tail: Vec<&std::ffi::OsStr> = Vec::new();
    while !existing.exists() {
        match existing.file_name() {
            Some(name) => {
                tail.push(name);
                match existing.parent() {
                    Some(p) => existing = p,
                    None => break,
                }
            }
            None => break,
        }
    }

    let mut resolved =
        std::fs::canonicalize(existing).unwrap_or_else(|_| existing.to_path_buf());
    for part in tail.into_iter().rev() {
        resolved.push(part);
    }
    let resolved = normalize_lexical(&resolved);

    if !resolved.starts_with(&root_canon) {
        return Err(format!(
            "Path escapes project root: {input}"
        ));
    }
    Ok(resolved)
}

/// Return path relative to `project_root` using forward slashes when possible.
pub fn relative_display(project_root: &Path, full_path: &Path) -> String {
    let root_canon =
        std::fs::canonicalize(project_root).unwrap_or_else(|_| normalize_lexical(project_root));
    let rel = full_path
        .strip_prefix(&root_canon)
        .or_else(|_| full_path.strip_prefix(project_root))
        .unwrap_or(full_path);
    rel.to_string_lossy().replace('\\', "/")
}

/// Match Freebuff's sensitive file policy (`cli/src/utils/create-run-config.ts`).
pub fn is_sensitive_file(path: &Path) -> bool {
    let Some(basename_raw) = path.file_name().and_then(|n| n.to_str()) else {
        return false;
    };
    let basename = basename_raw.to_ascii_lowercase();

    // `.env` and `.env.*` are blocked except `.example`/`.sample`/`.template`.
    if basename == ".env" || basename.starts_with(".env.") {
        if ALLOWED_ENV_SUFFIXES.iter().any(|s| basename.ends_with(s)) {
            return false;
        }
        return true;
    }

    if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
        let dotted = format!(".{}", ext.to_ascii_lowercase());
        if SENSITIVE_EXTENSIONS.contains(&dotted.as_str()) {
            return true;
        }
    }
    if SENSITIVE_BASENAMES.contains(&basename.as_str()) {
        return true;
    }
    if SENSITIVE_PREFIXES
        .iter()
        .any(|p| basename.starts_with(p) && !basename.ends_with(".pub"))
    {
        return true;
    }
    if SENSITIVE_SUFFIXES.iter().any(|s| basename.ends_with(s)) {
        return true;
    }
    if SENSITIVE_SUBSTRINGS.iter().any(|sub| basename.contains(sub)) {
        return true;
    }
    false
}

/// Remove provider API keys and explicit secret values before spawning a subprocess.
pub fn scrub_byok_env(
    base_env: impl IntoIterator<Item = (String, String)>,
    extra_secrets: &[String],
) -> HashMap<String, String> {
    let mut out = HashMap::new();
    for (k, v) in base_env {
        let lower = k.to_ascii_lowercase();
        let is_provider_key = (lower.contains("openrouter")
            || lower.contains("openai")
            || lower.contains("anthropic")
            || lower.contains("gemini")
            || lower.contains("freebuff_token")
            || lower.contains("codebuff_api_key"))
            && (lower.contains("api_key") || lower.contains("apikey") || lower.contains("token"));
        if is_provider_key {
            continue;
        }
        if extra_secrets
            .iter()
            .any(|secret| !secret.is_empty() && v == *secret)
        {
            continue;
        }
        out.insert(k, v);
    }
    out
}

/// Redact any known secret values from text returned to the LLM.
pub fn redact_secrets(text: &str, extra_secrets: &[String]) -> String {
    let mut out = text.to_string();
    for secret in extra_secrets {
        if secret.len() >= 8 && out.contains(secret.as_str()) {
            out = out.replace(secret.as_str(), "[REDACTED]");
        }
    }
    out
}

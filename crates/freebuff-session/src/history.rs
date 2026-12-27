use std::fs;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use freebuff_protocol::{ChatHistoryEntry, ChatMessage, ChatVariant};
use serde::{Deserialize, Serialize};

use crate::config::{ensure_private_dir, write_private_file_atomic};

pub const CHAT_MESSAGES_FILENAME: &str = "chat-messages.json";
pub const CHAT_META_FILENAME: &str = "chat-meta.json";
pub const CHAT_TITLE_FILENAME: &str = "chat-title.txt";
pub const RUN_STATE_FILENAME: &str = "run-state.json";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatMeta {
    pub message_count: usize,
    pub first_prompt: String,
}

pub fn chats_dir(project_data_dir: &Path) -> PathBuf {
    project_data_dir.join("chats")
}

pub fn chat_dir(project_data_dir: &Path, chat_id: &str) -> PathBuf {
    chats_dir(project_data_dir).join(chat_id)
}

fn first_user_prompt(messages: &[ChatMessage]) -> String {
    messages
        .iter()
        .find(|m| m.variant == ChatVariant::User)
        .map(|m| {
            let line = m.content.lines().next().unwrap_or("").trim();
            if line.chars().count() > 100 {
                line.chars().take(100).collect::<String>()
            } else if line.is_empty() {
                "(empty prompt)".to_string()
            } else {
                line.to_string()
            }
        })
        .unwrap_or_else(|| "(empty chat)".to_string())
}

pub fn save_chat(
    project_data_dir: &Path,
    chat_id: &str,
    title: Option<&str>,
    messages: &[ChatMessage],
) -> Result<(), String> {
    let dir = chat_dir(project_data_dir, chat_id);
    ensure_private_dir(&dir)?;

    let msgs_bytes = serde_json::to_vec(messages).map_err(|e| e.to_string())?;
    write_private_file_atomic(&dir.join(CHAT_MESSAGES_FILENAME), &msgs_bytes)?;

    let meta = ChatMeta {
        message_count: messages.len(),
        first_prompt: first_user_prompt(messages),
    };
    let meta_bytes = serde_json::to_vec(&meta).map_err(|e| e.to_string())?;
    write_private_file_atomic(&dir.join(CHAT_META_FILENAME), &meta_bytes)?;

    if let Some(t) = title.filter(|s| !s.trim().is_empty()) {
        write_private_file_atomic(&dir.join(CHAT_TITLE_FILENAME), t.trim().as_bytes())?;
    }
    Ok(())
}

pub fn load_chat(
    project_data_dir: &Path,
    chat_id: &str,
) -> Result<(Vec<ChatMessage>, Option<String>), String> {
    let dir = chat_dir(project_data_dir, chat_id);
    let raw = fs::read_to_string(dir.join(CHAT_MESSAGES_FILENAME))
        .map_err(|e| format!("Failed to read chat {chat_id}: {e}"))?;
    let messages: Vec<ChatMessage> = serde_json::from_str(&raw)
        .map_err(|e| format!("Corrupt chat-messages.json for {chat_id}: {e}"))?;
    let title = fs::read_to_string(dir.join(CHAT_TITLE_FILENAME))
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    Ok((messages, title))
}

pub fn delete_chat(project_data_dir: &Path, chat_id: &str) -> Result<(), String> {
    let dir = chat_dir(project_data_dir, chat_id);
    if dir.exists() {
        fs::remove_dir_all(&dir).map_err(|e| format!("Failed to delete chat {chat_id}: {e}"))?;
    }
    Ok(())
}

pub fn list_history(project_data_dir: &Path, max_chats: usize) -> Vec<ChatHistoryEntry> {
    let root = chats_dir(project_data_dir);
    let Ok(rd) = fs::read_dir(root) else {
        return Vec::new();
    };

    let mut dirs: Vec<(String, PathBuf, i64)> = rd
        .flatten()
        .filter_map(|e| {
            let path = e.path();
            let meta = fs::metadata(&path).ok()?;
            if !meta.is_dir() {
                return None;
            }
            let chat_id = e.file_name().to_string_lossy().into_owned();
            let mtime_ms = meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map(|d| d.as_millis().min(i64::MAX as u128) as i64)
                .unwrap_or(0);
            Some((chat_id, path, mtime_ms))
        })
        .collect();

    dirs.sort_by_key(|a| std::cmp::Reverse(a.2));
    let mut entries = Vec::new();

    for (chat_id, path, mtime_ms) in dirs.into_iter().take(max_chats) {
        let msgs_path = path.join(CHAT_MESSAGES_FILENAME);
        if !msgs_path.exists() {
            continue;
        }
        let title = fs::read_to_string(path.join(CHAT_TITLE_FILENAME))
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());

        if let Ok(meta_raw) = fs::read_to_string(path.join(CHAT_META_FILENAME)) {
            if let Ok(meta) = serde_json::from_str::<ChatMeta>(&meta_raw) {
                if meta.message_count > 0 {
                    entries.push(ChatHistoryEntry {
                        chat_id,
                        last_prompt: meta.first_prompt,
                        title,
                        timestamp_ms: mtime_ms,
                        message_count: meta.message_count,
                        unreadable: false,
                    });
                }
                continue;
            }
        }

        match fs::read_to_string(&msgs_path)
            .ok()
            .and_then(|s| serde_json::from_str::<Vec<ChatMessage>>(&s).ok())
        {
            Some(msgs) if !msgs.is_empty() => {
                entries.push(ChatHistoryEntry {
                    chat_id,
                    last_prompt: first_user_prompt(&msgs),
                    title,
                    timestamp_ms: mtime_ms,
                    message_count: msgs.len(),
                    unreadable: false,
                });
            }
            Some(_) => {}
            None => {
                entries.push(ChatHistoryEntry {
                    chat_id,
                    last_prompt: "(unreadable chat)".to_string(),
                    title,
                    timestamp_ms: mtime_ms,
                    message_count: 0,
                    unreadable: true,
                });
            }
        }
    }

    entries
}

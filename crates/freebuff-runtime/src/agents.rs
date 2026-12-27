use std::fs;
use std::path::Path;

use freebuff_llm::LlmToolDef;
use freebuff_protocol::{AgentSummary, SkillInfo};
use serde_json::json;

#[derive(Debug, Clone)]
pub struct AgentSpec {
    pub id: &'static str,
    pub display_name: &'static str,
    pub system_prompt: &'static str,
    pub allowed_tools: &'static [&'static str],
    pub max_steps: usize,
}

#[derive(Debug, Clone)]
pub struct LoadedSkill {
    pub name: String,
    pub description: String,
    pub body: String,
}

impl LoadedSkill {
    pub fn to_info(&self) -> SkillInfo {
        SkillInfo {
            name: self.name.clone(),
            description: self.description.clone(),
        }
    }
}

const ALL_ROOT_TOOLS: &[&str] = &[
    "read_files",
    "write_file",
    "str_replace",
    "change_file",
    "apply_patch",
    "code_search",
    "glob",
    "list_directory",
    "run_terminal_command",
    "code_map",
    "write_todos",
    "create_plan",
    "ask_user",
    "spawn_agents",
];

const READ_ONLY_TOOLS: &[&str] = &[
    "read_files",
    "code_search",
    "glob",
    "list_directory",
    "code_map",
];

pub fn builtin_agents() -> Vec<AgentSpec> {
    vec![
        AgentSpec {
            id: "base3",
            display_name: "Freebuff Agent",
            system_prompt: "You are Freebuff, a fast and careful coding agent running natively in Rust. Read relevant files before editing, make minimal surgical changes, verify with commands when appropriate, and reply concisely.",
            allowed_tools: ALL_ROOT_TOOLS,
            max_steps: 24,
        },
        AgentSpec {
            id: "base-chat",
            display_name: "Freebuff Chat",
            system_prompt: "You are Freebuff, a helpful coding assistant. Use tools only when needed to answer accurately and inspect the repository.",
            allowed_tools: ALL_ROOT_TOOLS,
            max_steps: 16,
        },
        AgentSpec {
            id: "file-explorer",
            display_name: "File Explorer",
            system_prompt: "Explore the repository structure and locate relevant files and symbols. You are read-only.",
            allowed_tools: READ_ONLY_TOOLS,
            max_steps: 10,
        },
        AgentSpec {
            id: "thinker",
            display_name: "Deep Thinker",
            system_prompt: "Analyze architecture, edge cases, and trade-offs carefully before proposing a concise solution. You are read-only.",
            allowed_tools: READ_ONLY_TOOLS,
            max_steps: 8,
        },
        AgentSpec {
            id: "reviewer",
            display_name: "Code Reviewer",
            system_prompt: "Review code for correctness, security, UTF-8 safety, edge cases, and maintainability. Cite exact files and lines. You are read-only.",
            allowed_tools: READ_ONLY_TOOLS,
            max_steps: 10,
        },
        AgentSpec {
            id: "researcher",
            display_name: "Codebase Researcher",
            system_prompt: "Search the codebase thoroughly and summarize findings concisely with exact paths and symbols. You are read-only.",
            allowed_tools: READ_ONLY_TOOLS,
            max_steps: 12,
        },
        AgentSpec {
            id: "basher",
            display_name: "Shell Runner",
            system_prompt: "Run targeted terminal commands to build, test, or inspect the project, and report exact outcomes.",
            allowed_tools: &["run_terminal_command", "read_files", "list_directory"],
            max_steps: 10,
        },
        AgentSpec {
            id: "context-pruner",
            display_name: "Context Pruner",
            system_prompt: "Distill prior conversation history into a concise summary preserving goals, decisions, modified files, and remaining steps.",
            allowed_tools: &[],
            max_steps: 2,
        },
    ]
}

pub fn find_agent(id: &str) -> AgentSpec {
    builtin_agents()
        .into_iter()
        .find(|a| a.id == id)
        .unwrap_or_else(|| builtin_agents().remove(0))
}

pub fn builtin_agent_summaries() -> Vec<AgentSummary> {
    builtin_agents()
        .into_iter()
        .map(|a| AgentSummary {
            id: a.id.to_string(),
            display_name: a.display_name.to_string(),
        })
        .collect()
}

pub fn native_tool_definitions(allowed: &[&str], mcp_tools: &[LlmToolDef]) -> Vec<LlmToolDef> {
    let mut defs = Vec::new();
    let allow = |name: &str| allowed.contains(&name);

    if allow("read_files") {
        defs.push(LlmToolDef {
            name: "read_files".into(),
            description: "Read one or more files relative to project root. Supports optional fileWindows line ranges and fullContent.".into(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "filePaths": { "type": "array", "items": { "type": "string" } },
                    "fileWindows": { "type": "object" },
                    "fullContent": { "type": "boolean" }
                },
                "required": ["filePaths"]
            }),
        });
    }
    if allow("write_file") {
        defs.push(LlmToolDef {
            name: "write_file".into(),
            description: "Atomically create or overwrite a file relative to project root.".into(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string" },
                    "content": { "type": "string" }
                },
                "required": ["path", "content"]
            }),
        });
    }
    if allow("str_replace") {
        defs.push(LlmToolDef {
            name: "str_replace".into(),
            description: "Replace exact text inside a file (supports allow_multiple and fuzzy trailing-whitespace fallback).".into(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string" },
                    "old_str": { "type": "string" },
                    "new_str": { "type": "string" },
                    "allow_multiple": { "type": "boolean" }
                },
                "required": ["path", "old_str", "new_str"]
            }),
        });
    }
    if allow("change_file") {
        defs.push(LlmToolDef {
            name: "change_file".into(),
            description: "Edit or write a file (accepts old_str/new_str or full content).".into(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string" },
                    "old_str": { "type": "string" },
                    "new_str": { "type": "string" },
                    "content": { "type": "string" }
                },
                "required": ["path"]
            }),
        });
    }
    if allow("apply_patch") {
        defs.push(LlmToolDef {
            name: "apply_patch".into(),
            description: "Apply a *** Begin Patch multi-file patch (Add, Update, Delete).".into(),
            parameters: json!({
                "type": "object",
                "properties": { "patch": { "type": "string" } },
                "required": ["patch"]
            }),
        });
    }
    if allow("code_search") {
        defs.push(LlmToolDef {
            name: "code_search".into(),
            description: "Search project files with regex or fixed strings (-i, -F, -w, -g, -C, -l, -c).".into(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "pattern": { "type": "string" },
                    "cwd": { "type": "string" },
                    "flags": { "type": "string" }
                },
                "required": ["pattern"]
            }),
        });
    }
    if allow("glob") {
        defs.push(LlmToolDef {
            name: "glob".into(),
            description: "Find files matching a glob pattern respecting .gitignore.".into(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "pattern": { "type": "string" },
                    "cwd": { "type": "string" },
                    "limit": { "type": "integer" }
                },
                "required": ["pattern"]
            }),
        });
    }
    if allow("list_directory") {
        defs.push(LlmToolDef {
            name: "list_directory".into(),
            description: "List subdirectories and files in a directory.".into(),
            parameters: json!({
                "type": "object",
                "properties": { "path": { "type": "string" } }
            }),
        });
    }
    if allow("run_terminal_command") {
        defs.push(LlmToolDef {
            name: "run_terminal_command".into(),
            description: "Run a shell command in the project directory with timeout and secret scrubbing.".into(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "command": { "type": "string" },
                    "cwd": { "type": "string" },
                    "timeout_seconds": { "type": "integer" }
                },
                "required": ["command"]
            }),
        });
    }
    if allow("code_map") {
        defs.push(LlmToolDef {
            name: "code_map".into(),
            description: "Compute native tree-sitter symbol scores and caller graphs for the given files.".into(),
            parameters: json!({
                "type": "object",
                "properties": { "files": { "type": "array", "items": { "type": "string" } } },
                "required": ["files"]
            }),
        });
    }
    if allow("write_todos") {
        defs.push(LlmToolDef {
            name: "write_todos".into(),
            description: "Update the user-visible task checklist.".into(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "todos": {
                        "type": "array",
                        "items": {
                            "type": "object",
                            "properties": {
                                "task": { "type": "string" },
                                "completed": { "type": "boolean" }
                            },
                            "required": ["task", "completed"]
                        }
                    }
                },
                "required": ["todos"]
            }),
        });
    }
    if allow("create_plan") {
        defs.push(LlmToolDef {
            name: "create_plan".into(),
            description: "Present a structured implementation plan block to the user.".into(),
            parameters: json!({
                "type": "object",
                "properties": { "plan": { "type": "string" } },
                "required": ["plan"]
            }),
        });
    }
    if allow("ask_user") {
        defs.push(LlmToolDef {
            name: "ask_user".into(),
            description: "Ask the user one or more structured questions and wait for their answers.".into(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "questions": {
                        "type": "array",
                        "items": {
                            "type": "object",
                            "properties": {
                                "question": { "type": "string" },
                                "header": { "type": "string" },
                                "multi_select": { "type": "boolean" },
                                "options": {
                                    "type": "array",
                                    "items": {
                                        "type": "object",
                                        "properties": {
                                            "label": { "type": "string" },
                                            "description": { "type": "string" }
                                        },
                                        "required": ["label"]
                                    }
                                }
                            },
                            "required": ["question"]
                        }
                    }
                },
                "required": ["questions"]
            }),
        });
    }
    if allow("spawn_agents") {
        defs.push(LlmToolDef {
            name: "spawn_agents".into(),
            description: "Spawn one or more specialized subagents (file-explorer, thinker, reviewer, researcher, basher).".into(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "agents": {
                        "type": "array",
                        "items": {
                            "type": "object",
                            "properties": {
                                "agent_type": { "type": "string" },
                                "prompt": { "type": "string" }
                            },
                            "required": ["agent_type", "prompt"]
                        }
                    }
                },
                "required": ["agents"]
            }),
        });
    }

    // Only root/capable agents inherit MCP tools.
    if allow("run_terminal_command") {
        defs.extend(mcp_tools.iter().cloned());
    }
    defs
}

/// Discover skills from `<project_root>/.agents/skills/*/SKILL.md` and `$HOME/.agents/skills/*/SKILL.md`.
pub fn discover_skills(project_root: &Path) -> Vec<LoadedSkill> {
    let mut roots = vec![project_root.join(".agents").join("skills")];
    let home = freebuff_session::config::home_dir();
    let user_skills = home.join(".agents").join("skills");
    if user_skills != roots[0] {
        roots.push(user_skills);
    }

    let mut found: Vec<LoadedSkill> = Vec::new();
    for dir in roots {
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let skill_file = entry.path().join("SKILL.md");
            if !skill_file.is_file() {
                continue;
            }
            let Ok(content) = fs::read_to_string(&skill_file) else {
                continue;
            };
            let fallback_name = entry.file_name().to_string_lossy().into_owned();
            let skill = parse_skill_markdown(&fallback_name, &content);
            if !found.iter().any(|s| s.name == skill.name) {
                found.push(skill);
            }
        }
    }
    found.sort_by(|a, b| a.name.cmp(&b.name));
    found
}

fn parse_skill_markdown(fallback_name: &str, content: &str) -> LoadedSkill {
    let mut name = fallback_name.to_string();
    let mut description = String::new();
    let mut body = content.to_string();

    if let Some(after_open) = content.strip_prefix("---\n") {
        if let Some(end_idx) = after_open.find("\n---") {
            let frontmatter = &after_open[..end_idx];
            body = after_open[end_idx + 4..].trim_start().to_string();
            for line in frontmatter.lines() {
                let trimmed = line.trim();
                if let Some(val) = trimmed.strip_prefix("name:") {
                    let v = val.trim().trim_matches('"').trim_matches('\'');
                    if !v.is_empty() {
                        name = v.to_string();
                    }
                } else if let Some(val) = trimmed.strip_prefix("description:") {
                    description = val.trim().trim_matches('"').trim_matches('\'').to_string();
                }
            }
        }
    }

    if description.is_empty() {
        description = body
            .lines()
            .find(|l| !l.trim().is_empty())
            .map(|l| l.trim().trim_start_matches('#').trim().chars().take(80).collect())
            .unwrap_or_else(|| format!("Run skill {name}"));
    }

    LoadedSkill {
        name,
        description,
        body,
    }
}

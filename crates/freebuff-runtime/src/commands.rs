use freebuff_protocol::SlashCommandInfo;

use crate::agents::LoadedSkill;

struct StaticSlashDef {
    id: &'static str,
    description: &'static str,
    aliases: &'static [&'static str],
}

/// All 24 built-in slash commands matching `cli/src/data/slash-commands.ts`.
const STATIC_SLASH_COMMANDS: &[StaticSlashDef] = &[
    StaticSlashDef { id: "import", description: "Review and import your Claude Code, Codex, or Cursor settings", aliases: &[] },
    StaticSlashDef { id: "help", description: "Display keyboard shortcuts and tips", aliases: &["h", "?"] },
    StaticSlashDef { id: "diagnostics", description: "Show local runtime resource usage and active MCP/tools", aliases: &["diag", "processes"] },
    StaticSlashDef { id: "interview", description: "AI asks a series of questions to flesh out request into a spec", aliases: &[] },
    StaticSlashDef { id: "plan", description: "Create a plan for how to implement a request", aliases: &[] },
    StaticSlashDef { id: "review", description: "Review code changes", aliases: &[] },
    StaticSlashDef { id: "compact", description: "Compact this conversation now: the agent continues from a summary", aliases: &[] },
    StaticSlashDef { id: "queue", description: "Edit, reorder, or delete the messages waiting to be sent", aliases: &["queued"] },
    StaticSlashDef { id: "todo", description: "View the current checklist and progress", aliases: &["todos"] },
    StaticSlashDef { id: "new", description: "Clear the conversation history and start a new chat", aliases: &["n", "clear", "c", "reset"] },
    StaticSlashDef { id: "history", description: "Browse and resume past conversations", aliases: &["chats"] },
    StaticSlashDef { id: "copy", description: "Copy the full conversation to the clipboard", aliases: &["copy-chat"] },
    StaticSlashDef { id: "export", description: "Write the full conversation to a file (.md or .json)", aliases: &["export-chat"] },
    StaticSlashDef { id: "feedback", description: "Share general feedback about Freebuff", aliases: &[] },
    StaticSlashDef { id: "bash", description: "Enter bash mode (\"!\" at beginning runs a shell command)", aliases: &["!"] },
    StaticSlashDef { id: "theme:toggle", description: "Toggle between light and dark mode", aliases: &[] },
    StaticSlashDef { id: "byok", description: "Manage direct OpenRouter or OpenAI-compatible inference", aliases: &["provider"] },
    StaticSlashDef { id: "model", description: "Choose the model for your next message", aliases: &[] },
    StaticSlashDef { id: "reasoning", description: "Choose reasoning effort for your next message model", aliases: &["effort", "think"] },
    StaticSlashDef { id: "deals", description: "Sponsored offers: /deals use <n> opens one, /deals off hides them", aliases: &[] },
    StaticSlashDef { id: "end-session", description: "End your current session", aliases: &[] },
    StaticSlashDef { id: "dashboard", description: "Open your usage, streak and account dashboard in the browser", aliases: &["usage", "stats", "streak"] },
    StaticSlashDef { id: "logout", description: "Sign out of your session", aliases: &["signout"] },
    StaticSlashDef { id: "exit", description: "Quit Freebuff Desktop", aliases: &["quit", "q"] },
];

pub fn build_slash_commands(skills: &[LoadedSkill]) -> Vec<SlashCommandInfo> {
    let mut list: Vec<SlashCommandInfo> = STATIC_SLASH_COMMANDS
        .iter()
        .map(|d| SlashCommandInfo {
            id: d.id.to_string(),
            label: d.id.to_string(),
            description: d.description.to_string(),
            aliases: d.aliases.iter().map(|s| (*s).to_string()).collect(),
            is_skill: false,
        })
        .collect();

    for skill in skills {
        let short_desc: String = if skill.description.chars().count() <= 50 {
            skill.description.clone()
        } else {
            let mut s: String = skill.description.chars().take(49).collect();
            s.push('…');
            s
        };
        list.push(SlashCommandInfo {
            id: format!("skill:{}", skill.name),
            label: format!("skill:{}", skill.name),
            description: short_desc,
            aliases: Vec::new(),
            is_skill: true,
        });
    }
    list
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedSlash {
    pub command: String,
    pub args: String,
}

/// Resolve leading `/cmd args` and aliases to canonical command ids.
pub fn parse_slash_command(input: &str) -> Option<ParsedSlash> {
    let trimmed = input.trim();
    let without_slash = trimmed.strip_prefix('/')?;
    if without_slash.is_empty() {
        return None;
    }
    let mut parts = without_slash.splitn(2, char::is_whitespace);
    let raw_cmd = parts.next()?.trim().to_ascii_lowercase();
    let args = parts.next().unwrap_or("").trim().to_string();

    let canonical = if raw_cmd.starts_with("skill:") {
        raw_cmd
    } else {
        match raw_cmd.as_str() {
            "h" | "?" => "help".to_string(),
            "diag" | "processes" => "diagnostics".to_string(),
            "queued" => "queue".to_string(),
            "todos" => "todo".to_string(),
            "n" | "clear" | "c" | "reset" => "new".to_string(),
            "chats" => "history".to_string(),
            "copy-chat" => "copy".to_string(),
            "export-chat" => "export".to_string(),
            "!" => "bash".to_string(),
            "provider" => "byok".to_string(),
            "effort" | "think" => "reasoning".to_string(),
            "usage" | "stats" | "streak" => "dashboard".to_string(),
            "signout" => "logout".to_string(),
            "quit" | "q" => "exit".to_string(),
            other => other.to_string(),
        }
    };

    Some(ParsedSlash {
        command: canonical,
        args,
    })
}

pub fn expand_prompt_command(parsed: &ParsedSlash, skills: &[LoadedSkill]) -> Option<String> {
    match parsed.command.as_str() {
        "interview" => Some(format!(
            "Interview me using the ask_user tool with concise, high-impact questions to turn this request into a clear specification before editing code:\n\n{}",
            parsed.args
        )),
        "plan" => Some(format!(
            "Inspect the relevant repository files (read-only first), then present a clear step-by-step plan using the create_plan tool for:\n\n{}",
            parsed.args
        )),
        cmd if cmd.starts_with("skill:") => {
            let name = cmd.strip_prefix("skill:")?;
            let skill = skills.iter().find(|s| s.name.eq_ignore_ascii_case(name))?;
            Some(format!(
                "<skill name=\"{}\">\n{}\n</skill>\n\n{}",
                skill.name, skill.body, parsed.args
            ))
        }
        _ => None,
    }
}

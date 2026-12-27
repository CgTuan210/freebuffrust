use std::collections::HashMap;
use std::future::Future;
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::Arc;
use std::time::{Duration, Instant};

use crossbeam_channel::Sender;
use freebuff_llm::{stream_chat_completion, LlmMessage, LlmRequest, LlmStreamEvent, ToolCallPayload};
use freebuff_protocol::{
    AskUserAnswer, AskUserOption, AskUserQuestion, ChatMessage, ChatVariant, ContentBlock,
    DeltaKind, ServerEvent, StreamStatus, TodoItem,
};
use freebuff_tools::ToolExecutor;
use serde_json::{json, Value};
use tokio::sync::{mpsc, oneshot, watch, Mutex};
use uuid::Uuid;

use crate::agents::{find_agent, native_tool_definitions, AgentSpec};
use crate::compaction::{compact_messages, estimate_tokens, DEFAULT_COMPACT_THRESHOLD_TOKENS};
use crate::mcp::McpManager;

const DELTA_FLUSH_MS: u64 = 25;
const MAX_SUBAGENT_DEPTH: usize = 2;

pub type AskUserWaiters = Arc<Mutex<HashMap<String, oneshot::Sender<(Vec<AskUserAnswer>, bool)>>>>;

#[derive(Clone)]
pub struct LlmTarget {
    pub endpoint_url: String,
    pub api_key: String,
    pub model: String,
    pub reasoning_effort: Option<String>,
    pub compress_gzip: bool,
    pub extra_headers: Vec<(String, String)>,
    pub extra_body_fields: Vec<(String, Value)>,
    pub body_signer: Option<freebuff_llm::BodySigner>,
}

#[derive(Clone)]
pub struct AgentRunContext {
    pub http: reqwest::Client,
    pub tool_executor: ToolExecutor,
    pub mcp: Arc<Mutex<McpManager>>,
    pub event_tx: Sender<ServerEvent>,
    pub on_event: Option<Arc<dyn Fn() + Send + Sync>>,
    pub ask_waiters: AskUserWaiters,
    pub steering: Arc<Mutex<Vec<String>>>,
    pub cancel_rx: watch::Receiver<bool>,
    pub project_data_dir: PathBuf,
    pub chat_id: String,
    pub llm: LlmTarget,
}

impl AgentRunContext {
    pub fn emit(&self, ev: ServerEvent) {
        let _ = self.event_tx.send(ev);
        if let Some(cb) = &self.on_event {
            cb();
        }
    }
}

struct DeltaCoalescer {
    message_id: String,
    agent_id: Option<String>,
    kind: Option<DeltaKind>,
    buf: String,
    last_flush: Instant,
}

impl DeltaCoalescer {
    fn new(message_id: String, agent_id: Option<String>) -> Self {
        Self {
            message_id,
            agent_id,
            kind: None,
            buf: String::new(),
            last_flush: Instant::now(),
        }
    }

    fn push(&mut self, ctx: &AgentRunContext, kind: DeltaKind, text: &str) {
        if text.is_empty() {
            return;
        }
        if self.kind.is_some() && self.kind != Some(kind) {
            self.flush(ctx);
        }
        self.kind = Some(kind);
        self.buf.push_str(text);
        if self.last_flush.elapsed() >= Duration::from_millis(DELTA_FLUSH_MS) {
            self.flush(ctx);
        }
    }

    fn flush(&mut self, ctx: &AgentRunContext) {
        if self.buf.is_empty() {
            return;
        }
        let Some(kind) = self.kind else {
            return;
        };
        let text = std::mem::take(&mut self.buf);
        self.last_flush = Instant::now();
        ctx.emit(ServerEvent::StreamDelta {
            message_id: self.message_id.clone(),
            kind,
            text,
            agent_id: self.agent_id.clone(),
        });
    }
}

pub struct TurnOutcome {
    pub llm_messages: Vec<LlmMessage>,
    pub ai_message: ChatMessage,
    pub todos: Vec<TodoItem>,
    pub credits: Option<f64>,
    pub error: Option<String>,
}

pub async fn run_root_turn(
    ctx: AgentRunContext,
    agent_id: &str,
    mut history: Vec<LlmMessage>,
    mut chat_transcript: Vec<ChatMessage>,
    mut todos: Vec<TodoItem>,
    user_prompt: String,
) -> TurnOutcome {
    let spec = find_agent(agent_id);
    if history.is_empty() || history.first().map(|m| m.role.as_str()) != Some("system") {
        history.insert(0, LlmMessage::system(spec.system_prompt));
    }
    history.push(LlmMessage::user(user_prompt.clone()));

    let ai_msg_id = format!("ai-{}", Uuid::new_v4());
    let mut ai_msg = ChatMessage {
        id: ai_msg_id.clone(),
        variant: ChatVariant::Ai,
        content: String::new(),
        blocks: Vec::new(),
        timestamp: chrono::Utc::now().to_rfc3339(),
        parent_id: None,
        agent: None,
        is_completion: true,
        is_complete: false,
        credits: None,
        user_error: None,
        attachments: Vec::new(),
        followups: Vec::new(),
    };

    ctx.emit(ServerEvent::MessageAdded {
        message: ai_msg.clone(),
    });
    ctx.emit(ServerEvent::StreamStatusChanged {
        status: StreamStatus::Waiting,
        is_retrying: false,
        is_capacity_wait: false,
        active_subagents: Vec::new(),
    });

    let result = run_agent_steps(
        &ctx,
        &spec,
        &ai_msg_id,
        None,
        0,
        &mut history,
        &mut ai_msg.content,
        &mut ai_msg.blocks,
        &mut todos,
    )
    .await;

    ai_msg.is_complete = true;
    ai_msg.credits = result.total_cost;
    ai_msg.user_error = result.error.clone();
    chat_transcript.push(ai_msg.clone());
    let _ = freebuff_session::save_chat(&ctx.project_data_dir, &ctx.chat_id, None, &chat_transcript);

    ctx.emit(ServerEvent::MessageCompleted {
        message_id: ai_msg_id,
        is_complete: true,
        credits: result.total_cost,
        error: result.error.clone(),
    });
    ctx.emit(ServerEvent::StreamStatusChanged {
        status: StreamStatus::Idle,
        is_retrying: false,
        is_capacity_wait: false,
        active_subagents: Vec::new(),
    });

    TurnOutcome {
        llm_messages: history,
        ai_message: ai_msg,
        todos,
        credits: result.total_cost,
        error: result.error,
    }
}

struct StepResult {
    total_cost: Option<f64>,
    error: Option<String>,
}

#[allow(clippy::too_many_arguments)]
fn run_agent_steps<'a>(
    ctx: &'a AgentRunContext,
    spec: &'a AgentSpec,
    message_id: &'a str,
    parent_agent_id: Option<&'a str>,
    depth: usize,
    history: &'a mut Vec<LlmMessage>,
    content_out: &'a mut String,
    blocks_out: &'a mut Vec<ContentBlock>,
    todos: &'a mut Vec<TodoItem>,
) -> Pin<Box<dyn Future<Output = StepResult> + Send + 'a>> {
    Box::pin(async move {
        let mut total_cost: Option<f64> = None;
        let mut last_error: Option<String> = None;
        let mut coalescer = DeltaCoalescer::new(
            message_id.to_string(),
            parent_agent_id.map(String::from),
        );

        for _step in 0..spec.max_steps {
            if *ctx.cancel_rx.borrow() {
                break;
            }

            if depth == 0 && estimate_tokens(history) > DEFAULT_COMPACT_THRESHOLD_TOKENS {
                let (compacted, note) = compact_messages(history, DEFAULT_COMPACT_THRESHOLD_TOKENS / 2);
                *history = compacted;
                ctx.emit(ServerEvent::UiSignal {
                    open_panel: None,
                    toast: Some(note),
                    clipboard_text: None,
                });
            }

            let mcp_tools = {
                let guard = ctx.mcp.lock().await;
                guard.tool_defs().to_vec()
            };
            let tools = native_tool_definitions(spec.allowed_tools, &mcp_tools);

            let req = LlmRequest {
                endpoint_url: ctx.llm.endpoint_url.clone(),
                api_key: ctx.llm.api_key.clone(),
                model: ctx.llm.model.clone(),
                messages: history.clone(),
                tools,
                reasoning_effort: ctx.llm.reasoning_effort.clone(),
                max_tokens: None,
                compress_gzip: ctx.llm.compress_gzip,
                extra_headers: ctx.llm.extra_headers.clone(),
                extra_body_fields: ctx.llm.extra_body_fields.clone(),
                body_signer: ctx.llm.body_signer.clone(),
            };

            let (tx, mut rx) = mpsc::unbounded_channel();
            let http = ctx.http.clone();
            let cancel_rx = ctx.cancel_rx.clone();
            let llm_task = tokio::spawn(async move {
                stream_chat_completion(&http, req, tx, cancel_rx).await;
            });

            if depth == 0 {
                ctx.emit(ServerEvent::StreamStatusChanged {
                    status: StreamStatus::Streaming,
                    is_retrying: false,
                    is_capacity_wait: false,
                    active_subagents: Vec::new(),
                });
            }

            let mut step_text = String::new();
            let mut step_calls: Vec<ToolCallPayload> = Vec::new();
            let mut saw_error = false;

            while let Some(ev) = rx.recv().await {
                match ev {
                    LlmStreamEvent::ReasoningDelta(r) => {
                        coalescer.push(ctx, DeltaKind::Reasoning, &r);
                    }
                    LlmStreamEvent::TextDelta(t) => {
                        step_text.push_str(&t);
                        content_out.push_str(&t);
                        coalescer.push(ctx, DeltaKind::Text, &t);
                    }
                    LlmStreamEvent::ToolCall(tc) => {
                        step_calls.push(tc);
                    }
                    LlmStreamEvent::Usage { cost, .. } => {
                        if let Some(c) = cost {
                            total_cost = Some(total_cost.unwrap_or(0.0) + c);
                        }
                    }
                    LlmStreamEvent::Error(e) => {
                        last_error = Some(e);
                        saw_error = true;
                        break;
                    }
                    LlmStreamEvent::Done => break,
                }
            }
            coalescer.flush(ctx);
            let _ = llm_task.await;

            if saw_error || *ctx.cancel_rx.borrow() {
                break;
            }

            if step_calls.is_empty() {
                if !step_text.is_empty() {
                    history.push(LlmMessage::assistant_text(step_text));
                }
                // Check if user steered mid-turn; if so continue loop.
                let steered = {
                    let mut g = ctx.steering.lock().await;
                    std::mem::take(&mut *g)
                };
                if steered.is_empty() {
                    break;
                }
                for msg in steered {
                    history.push(LlmMessage::user(msg));
                }
                continue;
            }

            let assistant_content = if step_text.is_empty() {
                None
            } else {
                Some(step_text)
            };
            history.push(LlmMessage::assistant_with_calls(
                assistant_content,
                step_calls.clone(),
            ));

            for call in step_calls {
                if *ctx.cancel_rx.borrow() {
                    break;
                }
                let result_str = execute_single_tool(
                    ctx,
                    message_id,
                    parent_agent_id,
                    depth,
                    &call,
                    blocks_out,
                    todos,
                )
                .await;
                history.push(LlmMessage::tool_result(call.id, result_str));
            }

            let steered = {
                let mut g = ctx.steering.lock().await;
                std::mem::take(&mut *g)
            };
            for msg in steered {
                history.push(LlmMessage::user(msg));
            }
        }

        StepResult {
            total_cost,
            error: last_error,
        }
    })
}

#[allow(clippy::too_many_arguments)]
async fn execute_single_tool(
    ctx: &AgentRunContext,
    message_id: &str,
    parent_agent_id: Option<&str>,
    depth: usize,
    call: &ToolCallPayload,
    blocks_out: &mut Vec<ContentBlock>,
    todos: &mut Vec<TodoItem>,
) -> String {
    match call.name.as_str() {
        "write_todos" => {
            let parsed_todos: Vec<TodoItem> = call
                .input
                .get("todos")
                .and_then(|v| serde_json::from_value(v.clone()).ok())
                .unwrap_or_default();
            *todos = parsed_todos.clone();
            ctx.emit(ServerEvent::TodoUpdated {
                items: parsed_todos.clone(),
            });
            let out = json!({ "updated": parsed_todos.len() }).to_string();
            push_tool_block(ctx, message_id, parent_agent_id, blocks_out, call, &out);
            out
        }
        "create_plan" => {
            let plan_text = call
                .input
                .get("plan")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            let block = ContentBlock::Plan {
                content: plan_text.clone(),
            };
            let idx = blocks_out.len();
            blocks_out.push(block.clone());
            ctx.emit(ServerEvent::BlockUpserted {
                message_id: message_id.to_string(),
                block_index: Some(idx),
                block,
                parent_agent_id: parent_agent_id.map(String::from),
            });
            let out = "Plan displayed to user.".to_string();
            push_tool_block(ctx, message_id, parent_agent_id, blocks_out, call, &out);
            out
        }
        "ask_user" => {
            let questions = parse_ask_user_questions(&call.input);
            let block_idx = blocks_out.len();
            let block = ContentBlock::AskUser {
                tool_call_id: call.id.clone(),
                questions: questions.clone(),
                answers: Vec::new(),
                skipped: false,
            };
            blocks_out.push(block.clone());
            ctx.emit(ServerEvent::BlockUpserted {
                message_id: message_id.to_string(),
                block_index: Some(block_idx),
                block,
                parent_agent_id: parent_agent_id.map(String::from),
            });

            let (tx, rx) = oneshot::channel();
            {
                let mut waiters = ctx.ask_waiters.lock().await;
                waiters.insert(call.id.clone(), tx);
            }
            ctx.emit(ServerEvent::AskUserRequested {
                tool_call_id: call.id.clone(),
                questions: questions.clone(),
            });

            let mut cancel_rx = ctx.cancel_rx.clone();
            let (answers, skipped) = tokio::select! {
                res = rx => res.unwrap_or_else(|_| (Vec::new(), true)),
                _ = cancel_rx.changed() => (Vec::new(), true),
            };
            {
                let mut waiters = ctx.ask_waiters.lock().await;
                waiters.remove(&call.id);
            }
            ctx.emit(ServerEvent::AskUserCleared);

            let updated = ContentBlock::AskUser {
                tool_call_id: call.id.clone(),
                questions,
                answers: answers.clone(),
                skipped,
            };
            blocks_out[block_idx] = updated.clone();
            ctx.emit(ServerEvent::BlockUpserted {
                message_id: message_id.to_string(),
                block_index: Some(block_idx),
                block: updated,
                parent_agent_id: parent_agent_id.map(String::from),
            });

            serde_json::to_string(&json!({ "answers": answers, "skipped": skipped }))
                .unwrap_or_else(|_| "{\"skipped\":true}".to_string())
        }
        "spawn_agents" => {
            if depth >= MAX_SUBAGENT_DEPTH {
                let err = "Maximum subagent nesting depth reached.".to_string();
                push_tool_block(ctx, message_id, parent_agent_id, blocks_out, call, &err);
                return err;
            }
            let agents_arr = call
                .input
                .get("agents")
                .and_then(|v| v.as_array())
                .cloned()
                .unwrap_or_default();
            let mut results = Vec::new();
            for item in agents_arr {
                let sub_type = item
                    .get("agent_type")
                    .and_then(|v| v.as_str())
                    .unwrap_or("researcher");
                let sub_prompt = item
                    .get("prompt")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string();
                let spec = find_agent(sub_type);
                let sub_id = format!("sub-{}", Uuid::new_v4());
                let block_idx = blocks_out.len();
                let init_block = ContentBlock::Agent {
                    agent_id: sub_id.clone(),
                    agent_name: spec.display_name.to_string(),
                    agent_type: spec.id.to_string(),
                    content: String::new(),
                    status: "running".to_string(),
                    blocks: Vec::new(),
                    initial_prompt: Some(sub_prompt.clone()),
                    is_collapsed: false,
                };
                blocks_out.push(init_block.clone());
                ctx.emit(ServerEvent::BlockUpserted {
                    message_id: message_id.to_string(),
                    block_index: Some(block_idx),
                    block: init_block,
                    parent_agent_id: parent_agent_id.map(String::from),
                });

                let mut sub_history = vec![
                    LlmMessage::system(spec.system_prompt),
                    LlmMessage::user(sub_prompt),
                ];
                let mut sub_content = String::new();
                let mut sub_blocks = Vec::new();
                let mut sub_todos = Vec::new();
                let res = run_agent_steps(
                    ctx,
                    &spec,
                    message_id,
                    Some(&sub_id),
                    depth + 1,
                    &mut sub_history,
                    &mut sub_content,
                    &mut sub_blocks,
                    &mut sub_todos,
                )
                .await;

                let done_block = ContentBlock::Agent {
                    agent_id: sub_id.clone(),
                    agent_name: spec.display_name.to_string(),
                    agent_type: spec.id.to_string(),
                    content: sub_content.clone(),
                    status: if res.error.is_some() {
                        "error".to_string()
                    } else {
                        "complete".to_string()
                    },
                    blocks: sub_blocks,
                    initial_prompt: None,
                    is_collapsed: false,
                };
                blocks_out[block_idx] = done_block.clone();
                ctx.emit(ServerEvent::BlockUpserted {
                    message_id: message_id.to_string(),
                    block_index: Some(block_idx),
                    block: done_block,
                    parent_agent_id: parent_agent_id.map(String::from),
                });
                results.push(json!({
                    "agent_type": spec.id,
                    "output": sub_content,
                    "error": res.error,
                }));
            }
            serde_json::to_string(&results).unwrap_or_else(|_| "[]".to_string())
        }
        name => {
            let block_idx = blocks_out.len();
            let running_block = ContentBlock::Tool {
                tool_call_id: call.id.clone(),
                tool_name: name.to_string(),
                input: call.input.clone(),
                output: None,
                agent_id: parent_agent_id.map(String::from),
                is_collapsed: false,
            };
            blocks_out.push(running_block.clone());
            ctx.emit(ServerEvent::BlockUpserted {
                message_id: message_id.to_string(),
                block_index: Some(block_idx),
                block: running_block,
                parent_agent_id: parent_agent_id.map(String::from),
            });

            let exec_res = if name.starts_with("mcp__") {
                let mut guard = ctx.mcp.lock().await;
                guard.call_tool(name, call.input.clone()).await
            } else {
                let tool_key = if name == "read_files" {
                    "read_files_formatted"
                } else {
                    name
                };
                ctx.tool_executor.execute(tool_key, call.input.clone()).await
            };

            let out_str = match exec_res {
                Ok(val) => serde_json::to_string(&val).unwrap_or_else(|_| val.to_string()),
                Err(err) => json!({ "error": err }).to_string(),
            };
            let done_block = ContentBlock::Tool {
                tool_call_id: call.id.clone(),
                tool_name: name.to_string(),
                input: call.input.clone(),
                output: Some(out_str.clone()),
                agent_id: parent_agent_id.map(String::from),
                is_collapsed: false,
            };
            blocks_out[block_idx] = done_block.clone();
            ctx.emit(ServerEvent::BlockUpserted {
                message_id: message_id.to_string(),
                block_index: Some(block_idx),
                block: done_block,
                parent_agent_id: parent_agent_id.map(String::from),
            });
            out_str
        }
    }
}

fn push_tool_block(
    ctx: &AgentRunContext,
    message_id: &str,
    parent_agent_id: Option<&str>,
    blocks_out: &mut Vec<ContentBlock>,
    call: &ToolCallPayload,
    output: &str,
) {
    let idx = blocks_out.len();
    let block = ContentBlock::Tool {
        tool_call_id: call.id.clone(),
        tool_name: call.name.clone(),
        input: call.input.clone(),
        output: Some(output.to_string()),
        agent_id: parent_agent_id.map(String::from),
        is_collapsed: false,
    };
    blocks_out.push(block.clone());
    ctx.emit(ServerEvent::BlockUpserted {
        message_id: message_id.to_string(),
        block_index: Some(idx),
        block,
        parent_agent_id: parent_agent_id.map(String::from),
    });
}

fn parse_ask_user_questions(input: &Value) -> Vec<AskUserQuestion> {
    let Some(arr) = input.get("questions").and_then(|v| v.as_array()) else {
        return Vec::new();
    };
    arr.iter()
        .filter_map(|q| {
            let question = q.get("question")?.as_str()?.to_string();
            let header = q.get("header").and_then(|v| v.as_str()).map(String::from);
            let multi_select = q
                .get("multi_select")
                .or_else(|| q.get("multiSelect"))
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            let options = q
                .get("options")
                .and_then(|v| v.as_array())
                .map(|opts| {
                    opts.iter()
                        .filter_map(|o| {
                            if let Some(s) = o.as_str() {
                                Some(AskUserOption {
                                    label: s.to_string(),
                                    description: None,
                                })
                            } else {
                                Some(AskUserOption {
                                    label: o.get("label")?.as_str()?.to_string(),
                                    description: o
                                        .get("description")
                                        .and_then(|v| v.as_str())
                                        .map(String::from),
                                })
                            }
                        })
                        .collect()
                })
                .unwrap_or_default();
            Some(AskUserQuestion {
                question,
                header,
                options,
                multi_select,
            })
        })
        .collect()
}

pub mod rpc;
pub mod types;

pub use rpc::*;
pub use types::*;

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn roundtrip_client_commands() {
        let commands = vec![
            ClientCommand::Initialize {
                cwd: Some("/tmp/demo".to_string()),
                continue_chat: true,
                continue_chat_id: Some("chat-1".to_string()),
            },
            ClientCommand::SelectProject {
                path: "/tmp/proj".to_string(),
            },
            ClientCommand::StartLogin,
            ClientCommand::CancelLogin,
            ClientCommand::LoginWithToken {
                token: "fb-test-token".to_string(),
            },
            ClientCommand::Logout,
            ClientCommand::RefreshSession,
            ClientCommand::SelectModel {
                model: "deepseek-flash".to_string(),
            },
            ClientCommand::SetReasoningEffort {
                model: "deepseek-flash".to_string(),
                effort: Some("high".to_string()),
            },
            ClientCommand::ConfirmAdmission,
            ClientCommand::EndSession,
            ClientCommand::SendMessage {
                content: "hello".to_string(),
                attachments: vec![PendingAttachment::File {
                    id: "f1".to_string(),
                    path: "src/main.rs".to_string(),
                    filename: "main.rs".to_string(),
                    is_directory: false,
                    content: "fn main() {}".to_string(),
                    note: Some("12 B".to_string()),
                }],
            },
            ClientCommand::RunSlashCommand {
                input: "/help".to_string(),
            },
            ClientCommand::RunBash {
                command: "echo ok".to_string(),
            },
            ClientCommand::StopRun,
            ClientCommand::RespondAskUser {
                tool_call_id: "tc-1".to_string(),
                answers: vec![AskUserAnswer {
                    question_index: 0,
                    selected_option: Some("Yes".to_string()),
                    selected_options: None,
                    other_text: None,
                }],
                skipped: false,
            },
            ClientCommand::ListHistory,
            ClientCommand::ResumeChat {
                chat_id: "c1".to_string(),
            },
            ClientCommand::DeleteChat {
                chat_id: "c1".to_string(),
            },
            ClientCommand::NewChat,
            ClientCommand::QueueAdd {
                content: "next".to_string(),
            },
            ClientCommand::QueueEdit {
                id: "q1".to_string(),
                content: "edited".to_string(),
            },
            ClientCommand::QueueRemove {
                id: "q1".to_string(),
            },
            ClientCommand::QueueMove {
                id: "q1".to_string(),
                to_index: 0,
            },
            ClientCommand::QueueTogglePause,
            ClientCommand::QueueClear,
            ClientCommand::GetByokStatus,
            ClientCommand::RunByokCommand {
                args: "list".to_string(),
            },
            ClientCommand::GetReviewDiff,
            ClientCommand::GetDiagnostics,
            ClientCommand::AdAction {
                action: "accept".to_string(),
                target: Some("owner/repo".to_string()),
            },
            ClientCommand::ExportConversation {
                format: "md".to_string(),
                path: None,
            },
            ClientCommand::Shutdown,
        ];

        for (idx, cmd) in commands.into_iter().enumerate() {
            let req = RpcRequest {
                id: format!("req-{idx}"),
                payload: cmd,
            };
            let encoded = serde_json::to_string(&req).expect("serialize request");
            let decoded: RpcRequest = serde_json::from_str(&encoded).expect("deserialize request");
            assert_eq!(req, decoded);
        }
    }

    #[test]
    fn roundtrip_nested_agent_and_unknown_blocks() {
        let msg = ChatMessage {
            id: "m-1".to_string(),
            variant: ChatVariant::Ai,
            content: String::new(),
            blocks: vec![
                ContentBlock::Text {
                    content: "Thinking...".to_string(),
                    text_type: Some("reasoning".to_string()),
                    status: Some("complete".to_string()),
                    is_collapsed: true,
                    thinking_id: Some("t-1".to_string()),
                },
                ContentBlock::Agent {
                    agent_id: "a-1".to_string(),
                    agent_name: "Explorer".to_string(),
                    agent_type: "file-explorer".to_string(),
                    content: "Scanning".to_string(),
                    status: "running".to_string(),
                    blocks: vec![ContentBlock::Tool {
                        tool_call_id: "tc-9".to_string(),
                        tool_name: "read_files".to_string(),
                        input: json!({ "paths": ["Cargo.toml"] }),
                        output: Some("[workspace]".to_string()),
                        agent_id: Some("a-1".to_string()),
                        is_collapsed: false,
                    }],
                    initial_prompt: Some("Find workspace".to_string()),
                    is_collapsed: false,
                },
                ContentBlock::Plan {
                    content: "1. Build\n2. Test".to_string(),
                },
                ContentBlock::SponsoredProposal {
                    target: "acme/tool".to_string(),
                    title: Some("Try Tool".to_string()),
                    summary: Some("Fast CI".to_string()),
                    state: Some("offered".to_string()),
                    answered: false,
                    busy: false,
                },
            ],
            timestamp: "2026-12-26T00:00:00Z".to_string(),
            parent_id: None,
            agent: None,
            is_completion: false,
            is_complete: false,
            credits: Some(0.0),
            user_error: None,
            attachments: vec![],
            followups: vec![SuggestedFollowup {
                prompt: "Run tests".to_string(),
                label: Some("Tests".to_string()),
            }],
        };

        let event = RpcMessage::Event {
            event: Box::new(ServerEvent::MessageAdded { message: msg }),
        };
        let s = serde_json::to_string(&event).expect("serialize event");
        let back: RpcMessage = serde_json::from_str(&s).expect("deserialize event");
        assert_eq!(event, back);

        let unknown_json = r#"{"type":"some-future-block","foo":123}"#;
        let unknown: ContentBlock = serde_json::from_str(unknown_json).expect("unknown fallback");
        assert_eq!(unknown, ContentBlock::Unknown);
    }

    #[test]
    fn roundtrip_server_events() {
        let events = vec![
            ServerEvent::StreamDelta {
                message_id: "m1".to_string(),
                kind: DeltaKind::Text,
                text: "hello ".to_string(),
                agent_id: Some("a1".to_string()),
            },
            ServerEvent::StreamStatusChanged {
                status: StreamStatus::Streaming,
                is_retrying: false,
                is_capacity_wait: true,
                active_subagents: vec!["a1".to_string()],
            },
            ServerEvent::AskUserRequested {
                tool_call_id: "ask-1".to_string(),
                questions: vec![AskUserQuestion {
                    question: "Pick one".to_string(),
                    header: Some("Choice".to_string()),
                    options: vec![AskUserOption {
                        label: "A".to_string(),
                        description: Some("Option A".to_string()),
                    }],
                    multi_select: false,
                }],
            },
            ServerEvent::UiSignal {
                open_panel: Some(UiPanel::Review),
                toast: Some("Saved".to_string()),
                clipboard_text: None,
            },
            ServerEvent::TodoUpdated {
                items: vec![TodoItem {
                    task: "Write tests".to_string(),
                    completed: true,
                }],
            },
        ];

        for event in events {
            let msg = RpcMessage::Event {
                event: Box::new(event),
            };
            let encoded = serde_json::to_string(&msg).unwrap();
            let decoded: RpcMessage = serde_json::from_str(&encoded).unwrap();
            assert_eq!(msg, decoded);
        }
    }
}

use super::*;

const PROMPT: &str = "Review the fruit counter.";
const REPLY_START: &str = "I found the **counter** in the orchard.\n\n```rust\nlet fruit = \"🍊\";";
const REPLY_END: &str = "\nlet count = 7;\n```\n\nThe total is **seven**.";
const LONG_THOUGHT: &str = "Reviewing the local fixture before counting. The orchard keeps two baskets, so I will read the counter first, then run its checks and compare both totals with the notes from last week.";
const CARDS: &str = include_str!("../../../../bruhs-peel/examples/appkit/transcript/cards.json");

pub(crate) struct Turn {
    pub(crate) model: Option<String>,
    pub(crate) elapsed: Duration,
}

impl ChatView {
    fn call(&mut self, id: &str, tool: &str, input: serde_json::Value) {
        self.apply_agent_event(AgentUiEvent::ToolCall {
            id: id.into(),
            tool: tool.into(),
            input,
        });
    }

    fn output(&mut self, id: &str, content: &str, is_error: bool) {
        self.apply_agent_event(AgentUiEvent::ToolResult {
            tool_use_id: id.into(),
            content: content.into(),
            is_error,
        });
    }

    fn read_call(&mut self) {
        self.call(
            "read",
            "Read",
            serde_json::json!({"file_path": "src/fruit.rs"}),
        );
    }

    fn check_call(&mut self) {
        self.call(
            "check",
            "Bash",
            serde_json::json!({"command": "cargo test", "description": "Verify the count"}),
        );
    }

    fn start_turn(&mut self, turn: &Turn) {
        self.initial_auth_pending = false;
        self.auth_status = DesktopAuthStatus::SignedIn(bruhs_desktop::auth::ClaudeAccount {
            user: Some("fixture@example.invalid".into()),
            ..Default::default()
        });
        self.thread_title = PROMPT.into();
        self.messages = vec![
            Message::user(PROMPT),
            Message::assistant_streaming(EpochMs::now().as_millis(), None),
        ];
        self.messages[1].model.clone_from(&turn.model);
        self.is_streaming = true;
    }

    fn open_only(&mut self, step: &str) {
        self.expanded_thinking.clear();
        self.expanded_rows.clear();
        if step == "thinking" {
            self.expanded_thinking.insert(1);
            return;
        }
        self.expanded_rows.insert("1:work".into(), true);
        let id = match step {
            "group" => return,
            "command" => "check",
            "failed" => "detached",
            id => id,
        };
        self.expanded_rows.insert(format!("1:tool:{id}"), true);
    }

    pub(crate) fn native_turn(&mut self, step: &str, turn: &Turn, cx: &mut Context<'_, Self>) {
        match step {
            "pending" => self.start_turn(turn),
            "progress" => {
                self.apply_agent_event(AgentUiEvent::Thinking(
                    "Reviewing the local fixture.".into(),
                ));
                self.apply_agent_event(AgentUiEvent::Text(REPLY_START.into()));
                self.read_call();
            }
            "activity" => {
                self.output("read", "const ORANGE: u32 = 7;", false);
                self.apply_agent_event(AgentUiEvent::Text(REPLY_END.into()));
                self.check_call();
            }
            "orphan" => {
                self.output("check", "Tests passed.", false);
                self.output("detached", "A follow-up check failed.", true);
            }
            "done" => self.apply_agent_event(AgentUiEvent::Done),
            "turn" => {
                self.apply_agent_event(AgentUiEvent::Thinking(LONG_THOUGHT.into()));
                self.apply_agent_event(AgentUiEvent::Text(format!("{REPLY_START}{REPLY_END}")));
                self.read_call();
                self.output(
                    "read",
                    "const ORANGE: u32 = 7;\nconst PANDAN: u32 = 4;",
                    false,
                );
                self.check_call();
                self.output(
                    "check",
                    "running 2 tests\ntest count ... ok\ntest total ... ok\nTests passed.",
                    false,
                );
                self.output("detached", "A follow-up check failed.", true);
                self.apply_agent_event(AgentUiEvent::Done);
            }
            "files" => {
                let calls: Vec<serde_json::Value> = serde_json::from_str(CARDS).expect("cards");
                for call in &calls {
                    let text = |key: &str| call[key].as_str().expect("card text");
                    self.call(text("id"), text("tool"), call["input"].clone());
                    self.output(text("id"), text("output"), false);
                }
                self.apply_agent_event(AgentUiEvent::Text("Done.".into()));
                self.apply_agent_event(AgentUiEvent::Done);
            }
            step => self.open_only(step),
        }
        assert_eq!(self.messages.len(), 2);
        if self.is_streaming {
            self.stream_started_at = Instant::now().checked_sub(turn.elapsed);
        }
        self.scroll_messages_to_bottom();
        cx.notify();
    }
}

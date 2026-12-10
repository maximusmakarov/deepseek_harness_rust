//! Chat data projection and diff helpers for the shell.

use serde_json::Value;

use crate::Message;

pub(crate) fn tool_diff_preview(name: &str, input: &serde_json::Value) -> String {
    fn lines(prefix: char, text: &str, limit: usize) -> String {
        let mut out = String::new();
        for line in text.lines().take(limit) {
            out.push(prefix);
            out.push_str(line);
            out.push('\n');
        }
        out
    }
    match name {
        "edit" => {
            let old = input["old_string"].as_str().unwrap_or_default();
            let new = input["new_string"].as_str().unwrap_or_default();
            if old.is_empty() && new.is_empty() {
                return String::new();
            }
            format!("\n{} {}", lines('-', old, 20), lines('+', new, 20))
        }
        "write" => input["content"]
            .as_str()
            .map(|content| format!("\n{}", lines('+', content, 20)))
            .unwrap_or_default(),
        "apply_patch" => input["patch"]
            .as_str()
            .map(|patch| {
                let body: Vec<&str> = patch.lines().take(40).collect();
                format!("\n{}", body.join("\n"))
            })
            .unwrap_or_default(),
        _ => String::new(),
    }
}

pub(crate) fn diff_line_class(line: &str) -> &'static str {
    if line.starts_with('+') {
        "diff-added"
    } else if line.starts_with('-') {
        "diff-deleted"
    } else if line.starts_with("@@") {
        "diff-hunk"
    } else {
        "diff-context"
    }
}

/// One tool call inside an assistant node (reference `ToolCallBlock` subset).
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ToolCallView {
    pub(crate) id: String,
    pub(crate) name: String,
    pub(crate) input: Value,
    pub(crate) summary: String,
    pub(crate) ok: Option<bool>,
    pub(crate) result: String,
}

/// One chat-view node: the shell's projection of a session message into the
/// reference turn/node model. `kind` is the keyed `conversation.chat.node`
/// renderer key (`user` / `assistant-step`), so a plugin that registers that key
/// replaces the built-in row.
/// One rendered chat row: which node, plus whether it closes its turn.
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct ChatRow {
    /// Session the row belongs to; part of the key, so a switch remounts rows.
    pub session: String,
    pub index: usize,
    /// Node key (`turn:seq`), the other half of the render key.
    pub key: String,
    pub turn: usize,
    pub seq: usize,
    pub message_id: String,
    /// The node ends its turn, so the turn tail renders after it.
    pub tail: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ChatNode {
    pub(crate) key: String,
    pub(crate) kind: String,
    pub(crate) turn: usize,
    pub(crate) status: String,
    pub(crate) text: String,
    pub(crate) reasoning: String,
    pub(crate) images: Vec<String>,
    pub(crate) calls: Vec<ToolCallView>,
    pub(crate) seq: usize,
    pub(crate) message_id: String,
}

impl ChatNode {
    pub(crate) fn placeholder(seq: usize) -> Self {
        Self {
            key: format!("0:{seq}"),
            kind: "assistant-step".into(),
            turn: 0,
            status: "settled".into(),
            text: String::new(),
            reasoning: String::new(),
            images: Vec::new(),
            calls: Vec::new(),
            seq,
            message_id: format!("m{seq}"),
        }
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.text.trim().is_empty()
            && self.reasoning.trim().is_empty()
            && self.images.is_empty()
            && self.calls.is_empty()
    }
}

pub(crate) fn block_type(block: &Value) -> &str {
    block
        .get("type")
        .and_then(Value::as_str)
        .unwrap_or_default()
}

pub(crate) fn image_url(block: &Value) -> Option<String> {
    let media = block
        .get("media_type")
        .and_then(Value::as_str)
        .unwrap_or("image/png");
    let data = block.get("data").and_then(Value::as_str)?;
    Some(format!("data:{media};base64,{data}"))
}

pub(crate) fn text_block(block: &Value) -> &str {
    block
        .get("text")
        .and_then(Value::as_str)
        .unwrap_or_default()
}

/// Project the session transcript into the reference turn/node model.
///
/// A user message opens a turn; assistant messages become `assistant-step`
/// nodes with text/reasoning/tool-call blocks; a `tool_result` block attaches to
/// the call it answers. This is the data the `conversation.chat.*` slots render.
pub(crate) fn build_chat_nodes(messages: &[Message]) -> Vec<ChatNode> {
    let mut nodes: Vec<ChatNode> = Vec::new();
    let mut turn = 0usize;
    for (seq, message) in messages.iter().enumerate() {
        match message.role.as_str() {
            "assistant" => {
                let mut node = ChatNode::placeholder(seq);
                node.kind = "assistant-step".into();
                node.turn = turn;
                for block in &message.content {
                    match block_type(block) {
                        "text" => {
                            if !node.text.is_empty() {
                                node.text.push_str("\n\n");
                            }
                            node.text.push_str(text_block(block));
                        }
                        "thinking" => node.reasoning.push_str(text_block(block)),
                        "tool_use" => {
                            let name = block
                                .get("name")
                                .and_then(Value::as_str)
                                .unwrap_or("tool")
                                .to_owned();
                            let input = block.get("input").cloned().unwrap_or(Value::Null);
                            let summary = tool_diff_preview(&name, &input);
                            node.calls.push(ToolCallView {
                                id: block
                                    .get("id")
                                    .and_then(Value::as_str)
                                    .unwrap_or_default()
                                    .to_owned(),
                                name,
                                input,
                                summary,
                                ok: None,
                                result: String::new(),
                            });
                        }
                        "image" => {
                            if let Some(url) = image_url(block) {
                                node.images.push(url);
                            }
                        }
                        _ => {}
                    }
                }
                node.key = format!("{turn}:{seq}");
                if !node.is_empty() {
                    nodes.push(node);
                }
            }
            "user" => {
                let mut text = String::new();
                let mut images = Vec::new();
                let mut results = Vec::new();
                for block in &message.content {
                    match block_type(block) {
                        "text" => {
                            if !text.is_empty() {
                                text.push_str("\n\n");
                            }
                            text.push_str(text_block(block));
                        }
                        "image" => {
                            if let Some(url) = image_url(block) {
                                images.push(url);
                            }
                        }
                        "tool_result" => results.push(block.clone()),
                        _ => {}
                    }
                }
                for block in results {
                    let id = block
                        .get("tool_use_id")
                        .and_then(Value::as_str)
                        .unwrap_or_default();
                    let ok = !block
                        .get("is_error")
                        .and_then(Value::as_bool)
                        .unwrap_or(false);
                    let content = block
                        .get("content")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_owned();
                    if let Some(call) = nodes
                        .iter_mut()
                        .rev()
                        .flat_map(|node| node.calls.iter_mut())
                        .find(|call| call.id == id)
                    {
                        call.ok = Some(ok);
                        call.result = content;
                    }
                }
                if text.trim().is_empty() && images.is_empty() {
                    continue;
                }
                turn += 1;
                nodes.push(ChatNode {
                    key: format!("{turn}:{seq}"),
                    kind: "user".into(),
                    turn,
                    status: "settled".into(),
                    text,
                    reasoning: String::new(),
                    images,
                    calls: Vec::new(),
                    seq,
                    message_id: format!("m{seq}"),
                });
            }
            _ => {}
        }
    }
    nodes
}

/// Rows for one session's chat: every node plus the turn-tail flag that the
/// list needs to draw a separator after the last node of a turn.
pub(crate) fn node_rows(session: &str, list: &[ChatNode]) -> Vec<ChatRow> {
    let mut rows = Vec::with_capacity(list.len());
    for (index, node) in list.iter().enumerate() {
        let tail = list
            .get(index + 1)
            .map(|next| next.turn != node.turn)
            .unwrap_or(true);
        rows.push(ChatRow {
            session: session.to_owned(),
            index,
            key: node.key.clone(),
            turn: node.turn,
            seq: node.seq,
            message_id: node.message_id.clone(),
            tail,
        });
    }
    rows
}

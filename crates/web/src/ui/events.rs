//! Chat event projection and the composer's data models.
//!
//! Turns the SSE stream into chat nodes, keeps the attachment/queue models the
//! composer edits and sends one assembled turn to the server.

use leptos::prelude::*;
use serde::Deserialize;
use serde_json::Value;
use wasm_bindgen_futures::spawn_local;
use wasm_bindgen::JsCast;
use wasm_bindgen::closure::Closure;
use web_sys::{EventSource, MessageEvent};

use crate::ui::api::{ApprovalInfo, QuestionInfo, SessionResponse, UsageView};
use crate::ui::chat::{ChatNode, ToolCallView, build_chat_nodes, tool_diff_preview};
use crate::ui::modes::{ACCESS_OPTIONS, PRESET_OPTIONS};
use crate::ui::net::{SOURCE, events_url, get_json, post_json};

/// Turn ordinal of the chat the streaming answer belongs to.
pub(crate) fn current_turn(nodes: &[ChatNode]) -> usize {
    nodes.last().map(|node| node.turn).unwrap_or(0)
}

/// Appends streamed assistant text to the running node (or opens one).
pub(crate) fn push_text(nodes: RwSignal<Vec<ChatNode>>, streaming: RwSignal<bool>, text: &str) {
    nodes.update(|items| {
        if streaming.get_untracked()
            && let Some(last) = items.last_mut()
            && last.kind == "assistant-step"
            && last.status == "running"
            && last.calls.is_empty()
        {
            last.text.push_str(text);
            return;
        }
        let turn = current_turn(items);
        let seq = items.len();
        let mut node = ChatNode::placeholder(seq);
        node.kind = "assistant-step".into();
        node.turn = turn;
        node.status = "running".into();
        node.text = text.to_owned();
        node.key = format!("{turn}:{seq}");
        items.push(node);
    });
    streaming.set(true);
}

/// Ensures a running assistant node exists for a tool call.
pub(crate) fn running_assistant(nodes: &mut Vec<ChatNode>) -> Option<&mut ChatNode> {
    let needs_push = !matches!(
        nodes.last(),
        Some(node) if node.kind == "assistant-step" && node.status == "running"
    );
    if needs_push {
        let turn = current_turn(nodes);
        let seq = nodes.len();
        let mut node = ChatNode::placeholder(seq);
        node.kind = "assistant-step".into();
        node.turn = turn;
        node.status = "running".into();
        node.key = format!("{turn}:{seq}");
        nodes.push(node);
    }
    nodes.last_mut()
}

pub(crate) fn push_tool_start(
    nodes: RwSignal<Vec<ChatNode>>,
    streaming: RwSignal<bool>,
    name: &str,
    summary: &str,
    input: Value,
) {
    let preview = tool_diff_preview(name, &input);
    nodes.update(|items| {
        let Some(node) = running_assistant(items) else {
            return;
        };
        let seq = node.calls.len();
        node.calls.push(ToolCallView {
            id: format!("call-{seq}"),
            name: name.to_owned(),
            input,
            summary: if summary.is_empty() {
                preview
            } else {
                format!("{summary}{preview}")
            },
            ok: None,
            result: String::new(),
        });
    });
    streaming.set(true);
}

pub(crate) fn push_tool_end(nodes: RwSignal<Vec<ChatNode>>, name: &str, ok: bool, content: &str) {
    nodes.update(|items| {
        let pending = items
            .iter_mut()
            .rev()
            .flat_map(|node| node.calls.iter_mut())
            .find(|call| call.name == name && call.ok.is_none());
        match pending {
            Some(call) => {
                call.ok = Some(ok);
                call.result = content.to_owned();
            }
            None => {
                let Some(node) = running_assistant(items) else {
                    return;
                };
                let seq = node.calls.len();
                node.calls.push(ToolCallView {
                    id: format!("call-{seq}"),
                    name: name.to_owned(),
                    input: Value::Null,
                    summary: String::new(),
                    ok: Some(ok),
                    result: content.to_owned(),
                });
            }
        }
    });
}

// The chat tile owns independent write-only signals; grouping them would add a
// wrapper struct used at exactly one call site.
#[allow(clippy::too_many_arguments)]
pub(crate) fn connect_events(
    session: String,
    token: String,
    nodes: RwSignal<Vec<ChatNode>>,
    streaming: RwSignal<bool>,
    busy: RwSignal<bool>,
    status: RwSignal<String>,
    approval: RwSignal<Option<ApprovalInfo>>,
    question: RwSignal<Option<QuestionInfo>>,
    usage: RwSignal<UsageView>,
    queue_version: RwSignal<u32>,
    on_open: Option<Box<dyn Fn() + 'static>>,
) -> bool {
    let url = events_url(
        &format!("/v1/sessions/{session}/events"),
        &token,
    );
    let Ok(source) = EventSource::new(&url) else {
        status.set("events: error".into());
        return false;
    };
    if let Some(on_open) = on_open {
        // Until the SSE response is open the server has not subscribed us, so
        // a turn dispatched earlier could emit its first events (text,
        // approval) into the void. The new-session path gates its first turn
        // on this callback.
        let on_open = Closure::<dyn FnMut()>::new(on_open);
        source.set_onopen(Some(on_open.as_ref().unchecked_ref()));
        on_open.forget();
    }
    let event_session = session.clone();
    let on_message = Closure::<dyn FnMut(MessageEvent)>::new(move |event: MessageEvent| {
        let Some(data) = event.data().as_string() else {
            return;
        };
        let Ok(value) = serde_json::from_str::<Value>(&data) else {
            return;
        };
        match value["type"].as_str().unwrap_or_default() {
            "resync" => {
                // The broadcast channel dropped events while the tab was behind:
                // re-read the journal so tool cards stop diverging from it.
                let session = event_session.clone();
                let token_value = token.clone();
                let status = status;
                spawn_local(async move {
                    status.set("resync…".into());
                    match get_json::<SessionResponse>(&format!("/v1/sessions/{session}"), &token_value)
                        .await
                    {
                        Ok(data) => {
                            nodes.set(build_chat_nodes(&data.messages));
                            usage.set(data.usage);
                            status.set("resynced".into());
                        }
                        Err(error) => status.set(format!("resync error: {error}")),
                    }
                });
            }
            "text" => {
                if let Some(text) = value["text"].as_str() {
                    push_text(nodes, streaming, text);
                }
            }
            "tool_start" => {
                let name = value["name"].as_str().unwrap_or("tool");
                let summary = value["summary"].as_str().unwrap_or("");
                // `input` travels as a JSON string (capped server-side), so it
                // has to be parsed before the diff fields can be read.
                let parsed: serde_json::Value = value["input"]
                    .as_str()
                    .and_then(|raw| serde_json::from_str(raw).ok())
                    .unwrap_or_default();
                push_tool_start(nodes, streaming, name, summary, parsed);
            }
            "tool_end" => {
                let name = value["name"].as_str().unwrap_or("tool");
                let ok = value["ok"].as_bool().unwrap_or(true);
                let content = value["content"].as_str().unwrap_or("").trim();
                push_tool_end(nodes, name, ok, content);
            }
            "question" => {
                question.set(Some(QuestionInfo {
                    id: value["id"].as_str().unwrap_or_default().to_owned(),
                    question: value["question"].as_str().unwrap_or_default().to_owned(),
                    options: value["options"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(|option| option.as_str().map(ToOwned::to_owned))
                        .collect(),
                }));
            }
            "approval" => {
                approval.set(Some(ApprovalInfo {
                    id: value["id"].as_str().unwrap_or_default().to_owned(),
                    tool: value["tool"].as_str().unwrap_or_default().to_owned(),
                    summary: value["summary"].as_str().unwrap_or_default().to_owned(),
                    reason: value["reason"].as_str().unwrap_or_default().to_owned(),
                }));
            }
            "review" => {
                let tool = value["tool"].as_str().unwrap_or("tool");
                let allow = value["allow"].as_bool().unwrap_or(false);
                let reason = value["reason"].as_str().unwrap_or_default();
                status.set(format!(
                    "auto review · {tool} · {} · {reason}",
                    if allow { "allowed" } else { "denied" }
                ));
            }
            "queue" => {
                // The server started a persisted follow-up turn; re-read the
                // list so the dock drops the row it consumed. Ignore events
                // that belong to a session this stream is not showing.
                if value["session_id"].as_str() == Some(event_session.as_str()) {
                    queue_version.update(|version| *version += 1);
                }
            }
            "turn_started" => {
                // Server-started queued turn: the shell never sent this prompt
                // itself, so append the user row here.
                let text = value["prompt"].as_str().unwrap_or_default().to_owned();
                let images: Vec<String> = value["images"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|image| image.as_str().map(ToOwned::to_owned))
                    .collect();
                nodes.update(|items| {
                    let turn = items.iter().filter(|node| node.kind == "user").count() + 1;
                    let seq = items.len();
                    items.push(ChatNode {
                        key: format!("{turn}:{seq}"),
                        kind: "user".into(),
                        turn,
                        status: "settled".into(),
                        text: if text.trim().is_empty() {
                            "Queued attachment".to_owned()
                        } else {
                            text
                        },
                        reasoning: String::new(),
                        images,
                        calls: Vec::new(),
                        seq,
                        message_id: format!("m{seq}"),
                    });
                });
            }
            "done" => {
                streaming.set(false);
                busy.set(false);
                status.set("done".into());
                if let Ok(report) = serde_json::from_value::<UsageView>(value["usage"].clone()) {
                    usage.update(|total| {
                        total.input_tokens += report.input_tokens;
                        total.output_tokens += report.output_tokens;
                        total.cache_creation_input_tokens += report.cache_creation_input_tokens;
                        total.cache_read_input_tokens += report.cache_read_input_tokens;
                        total.last_input_tokens = report.input_tokens;
                        total.steps += value["steps"].as_u64().unwrap_or(0);
                    });
                }
                let text = value["text"].as_str().unwrap_or_default().to_owned();
                nodes.update(|items| {
                    if let Some(last) = items.last_mut()
                        && last.kind == "assistant-step"
                    {
                        if !text.is_empty() {
                            last.text = text.clone();
                        }
                        last.status = "settled".into();
                    } else if !text.is_empty() {
                        let turn = current_turn(items);
                        let seq = items.len();
                        let mut node = ChatNode::placeholder(seq);
                        node.turn = turn;
                        node.text = text.clone();
                        node.key = format!("{turn}:{seq}");
                        items.push(node);
                    }
                });
                if text.is_empty() {
                    nodes.update(|items| {
                        let turn = current_turn(items);
                        let seq = items.len();
                        let mut node = ChatNode::placeholder(seq);
                        node.turn = turn;
                        node.key = format!("{turn}:{seq}");
                        node.text = "Turn finished without a text answer.".into();
                        items.push(node);
                    });
                }
            }
            "cancelled" => {
                streaming.set(false);
                busy.set(false);
                status.set("cancelled".into());
                nodes.update(|items| {
                    if let Some(last) = items.last_mut() {
                        last.status = "interrupted".into();
                    }
                });
            }
            "error" => {
                streaming.set(false);
                busy.set(false);
                let message = value["message"].as_str().unwrap_or("error");
                status.set(format!("error: {message}"));
                nodes.update(|items| {
                    if let Some(last) = items.last_mut() {
                        last.status = "interrupted".into();
                    }
                    // A failed turn still needs a visible terminal message;
                    // otherwise the last thing on screen is a tool card.
                    let turn = current_turn(items);
                    let seq = items.len();
                    let mut node = ChatNode::placeholder(seq);
                    node.turn = turn;
                    node.key = format!("{turn}:{seq}");
                    node.text = format!("Turn failed: {message}");
                    node.status = "error".into();
                    items.push(node);
                });
            }
            _ => {}
        }
    });
    source.set_onmessage(Some(on_message.as_ref().unchecked_ref()));
    SOURCE.with(|slot| {
        if let Some((previous, _)) = slot.borrow_mut().take() {
            previous.close();
        }
        *slot.borrow_mut() = Some((source, on_message));
    });
    true
}

/// Owner share of one chat node (reference `ChatNodeOwnerProps`): the node
/// itself plus the render-site callbacks, which travel as `$callback` markers.
#[derive(Clone, PartialEq)]
pub(crate) struct UiAttachment {
    pub(crate) id: u32,
    pub(crate) name: String,
    pub(crate) media_type: String,
    pub(crate) data: String,
    pub(crate) preview: String,
}

/// Image previews of the user bubble: non-image attachments have an empty
/// preview and must not become an empty `<img>` (or inflate imageCount).
pub(crate) fn attachment_previews(attachments: &[UiAttachment]) -> Vec<String> {
    attachments
        .iter()
        .filter(|attachment| !attachment.preview.is_empty())
        .map(|attachment| attachment.preview.clone())
        .collect()
}

pub(crate) fn read_attachment_files(
    files: web_sys::FileList,
    attachments: RwSignal<Vec<UiAttachment>>,
    next_id: RwSignal<u32>,
    note: RwSignal<String>,
) {
    for index in 0..files.length() {
        let Some(file) = files.get(index) else {
            continue;
        };
        let file_media = file.type_().to_ascii_lowercase();
        let name = file.name();
        if file.size() > 8.0 * 1024.0 * 1024.0 {
            note.set(format!("{name} is larger than 8 MiB"));
            continue;
        }
        if !dshr_attachment::accepted(&file_media, &name) {
            note.set(format!("{name} has an unsupported type"));
            continue;
        }
        if attachments.get_untracked().len() >= 5 {
            note.set("At most 5 attachments per message".to_owned());
            break;
        }
        let Ok(reader) = web_sys::FileReader::new() else {
            continue;
        };
        let reader_for_load = reader.clone();
        let onload = Closure::once_into_js(move |_event: web_sys::Event| {
            let Ok(result) = reader_for_load.result() else {
                return;
            };
            let Some(url) = result.as_string() else {
                return;
            };
            let Some((prefix, data)) = url.split_once(',') else {
                return;
            };
            let declared = prefix
                .trim_start_matches("data:")
                .split(';')
                .next()
                .unwrap_or_default()
                .to_owned();
            let media_type = if file_media.is_empty() || file_media == "application/octet-stream" {
                declared
            } else {
                file_media
            };
            let data = data.to_owned();
            // Only images get an inline preview; other files render as chips.
            let preview = if media_type.starts_with("image/") {
                url
            } else {
                String::new()
            };
            let id = next_id.get_untracked();
            next_id.set(id + 1);
            attachments.update(|list| {
                list.push(UiAttachment {
                    id,
                    name,
                    media_type,
                    data,
                    preview,
                });
            });
            note.set(String::new());
        });
        reader.set_onload(Some(onload.unchecked_ref()));
        let _ = reader.read_as_data_url(&file);
    }
}

/// One message held back while a turn is running. The shell queues locally
/// because the server answers 409 to a turn started while one is active; the
/// queue drains one item at a time when that turn settles.
#[derive(Clone, PartialEq)]
pub(crate) struct QueuedTurn {
    pub(crate) id: u32,
    pub(crate) text: String,
    pub(crate) preset: String,
    pub(crate) access: String,
    pub(crate) attachments: Vec<UiAttachment>,
}

#[derive(Clone, Debug, Default, Deserialize)]
pub(crate) struct SessionQueueResponse {
    #[serde(default)]
    pub(crate) turns: Vec<Value>,
}

pub(crate) fn queued_turn_value(item: &QueuedTurn) -> Value {
    serde_json::json!({
        "prompt": item.text,
        "preset": item.preset,
        "access": item.access,
        "attachments": item
            .attachments
            .iter()
            .map(|attachment| serde_json::json!({
                "name": attachment.name,
                "media_type": attachment.media_type,
                "data": attachment.data,
            }))
            .collect::<Vec<_>>(),
    })
}

pub(crate) fn queued_turn_from_value(value: &Value, id: u32) -> Option<QueuedTurn> {
    let text = value["prompt"].as_str().unwrap_or_default().to_owned();
    let attachments: Vec<UiAttachment> = value["attachments"]
        .as_array()
        .into_iter()
        .flatten()
        .enumerate()
        .filter_map(|(index, attachment)| {
            let media_type = attachment["media_type"].as_str()?.to_owned();
            let data = attachment["data"].as_str()?.to_owned();
            let name = attachment["name"].as_str().unwrap_or_default().to_owned();
            let preview = if media_type.starts_with("image/") {
                format!("data:{media_type};base64,{data}")
            } else {
                String::new()
            };
            Some(UiAttachment {
                id: index as u32 + 1,
                name,
                media_type,
                data,
                preview,
            })
        })
        .collect();
    if text.trim().is_empty() && attachments.is_empty() {
        return None;
    }
    let preset = value["preset"]
        .as_str()
        .filter(|preset| PRESET_OPTIONS.iter().any(|option| option.key == *preset))
        .unwrap_or("coding")
        .to_owned();
    let access = value["access"]
        .as_str()
        .filter(|access| ACCESS_OPTIONS.iter().any(|option| option.key == *access))
        .unwrap_or("workspace_write")
        .to_owned();
    Some(QueuedTurn {
        id,
        text,
        preset,
        access,
        attachments,
    })
}

#[derive(Clone, PartialEq)]
pub(crate) struct TodoItemView {
    pub(crate) content: String,
    pub(crate) status: String,
}

/// Latest plan from the transcript: the `todo` tool replaces the whole list on
/// every call, so the last call's input is the current plan. A reload rebuilds
/// the same calls from the session journal, so the panel survives navigation.
pub(crate) fn current_todos(nodes: &[ChatNode]) -> Vec<TodoItemView> {
    for node in nodes.iter().rev() {
        for call in node.calls.iter().rev() {
            if call.name != "todo" {
                continue;
            }
            let Some(items) = call.input.get("items").and_then(Value::as_array) else {
                continue;
            };
            return items
                .iter()
                .filter_map(|item| {
                    Some(TodoItemView {
                        content: item.get("content")?.as_str()?.to_owned(),
                        status: item
                            .get("status")
                            .and_then(Value::as_str)
                            .unwrap_or("pending")
                            .to_owned(),
                    })
                })
                .collect();
        }
    }
    Vec::new()
}

/// Starts one turn: the user node is projected immediately and the request is
/// fired without waiting, so the composer is free for the next message.
#[allow(clippy::too_many_arguments)]
/// One user submission as the composer assembled it.
pub(crate) struct TurnSubmission {
    pub(crate) session: String,
    pub(crate) token: String,
    pub(crate) preset: String,
    pub(crate) access: String,
    pub(crate) text: String,
    pub(crate) attachments: Vec<UiAttachment>,
}

/// Chat signals a turn writes to.
#[derive(Clone, Copy)]
pub(crate) struct TurnSignals {
    pub(crate) nodes: RwSignal<Vec<ChatNode>>,
    pub(crate) busy: RwSignal<bool>,
    pub(crate) streaming: RwSignal<bool>,
    pub(crate) status: RwSignal<String>,
}

pub(crate) fn dispatch_turn(submission: TurnSubmission, ui: TurnSignals) {
    let TurnSubmission {
        session,
        token,
        preset,
        access,
        text,
        attachments,
    } = submission;
    let TurnSignals {
        nodes,
        busy,
        streaming,
        status,
    } = ui;
    let images = attachment_previews(&attachments);
    nodes.update(|items| {
        let turn = items.iter().filter(|node| node.kind == "user").count() + 1;
        let seq = items.len();
        items.push(ChatNode {
            key: format!("{turn}:{seq}"),
            kind: "user".into(),
            turn,
            status: "settled".into(),
            text: text.clone(),
            reasoning: String::new(),
            images,
            calls: Vec::new(),
            seq,
            message_id: format!("m{seq}"),
        });
    });
    busy.set(true);
    streaming.set(false);
    let attachment_values: Vec<Value> = attachments
        .into_iter()
        .map(|attachment| {
            serde_json::json!({
                "name": attachment.name,
                "media_type": attachment.media_type,
                "data": attachment.data,
            })
        })
        .collect();
    spawn_local(async move {
        let result = post_json::<Value>(
            &format!("/v1/sessions/{session}/turns"),
            &token,
            &serde_json::json!({
                "prompt": text,
                "preset": preset,
                "access": access,
                "attachments": attachment_values,
            }),
        )
        .await;
        if let Err(error) = result {
            status.set(format!("error: {error}"));
            busy.set(false);
        }
    });
}


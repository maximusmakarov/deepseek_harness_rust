//! The composer form: textarea, attachments, mode/access chips, send and cancel.
//!
//! The form receives the signals it edits and the actions as `Copy` closures, so
//! every handler, class and slot below is the code that used to live in `App`.

use leptos::prelude::*;
use wasm_bindgen::JsCast;
use serde_json::Value;
use wasm_bindgen_futures::spawn_local;

use crate::ui::api::{ActiveModel, ProviderInfo, SessionSummary, UsageView, format_tokens};
use crate::ui::events::{UiAttachment, read_attachment_files};
use crate::ui::net::{post_json, save_draft};
use crate::ui::icons::Icon;
use crate::ui::modes::{
    sends_on_enter,
    ACCESS_OPTIONS, PresetOption, access_available, access_label, preset_icon, preset_label,
    preset_role, store_access,
};
use crate::ui::slots::SlotRegion;

/// The whole composer form.
#[allow(clippy::too_many_arguments)]
pub(crate) fn composer(
    prompt: RwSignal<String>,
    attachments: RwSignal<Vec<UiAttachment>>,
    attachment_note: RwSignal<String>,
    attachment_next_id: RwSignal<u32>,
    busy: RwSignal<bool>,
    preset: RwSignal<String>,
    access: RwSignal<String>,
    preset_menu_open: RwSignal<bool>,
    access_menu_open: RwSignal<bool>,
    preset_index: RwSignal<usize>,
    server_access: RwSignal<String>,
    full_access_confirm: RwSignal<bool>,
    full_access_ack: RwSignal<bool>,
    visible_presets: Memo<Vec<PresetOption>>,
    slash_query: Memo<Option<String>>,
    providers: RwSignal<Vec<ProviderInfo>>,
    enter_to_send: RwSignal<bool>,
    active_model: RwSignal<ActiveModel>,
    token: RwSignal<String>,
    status: RwSignal<String>,
    usage: RwSignal<UsageView>,
    context_window: Memo<Option<u64>>,
    show_preset_menu: impl Fn() -> bool + Copy + Send + Sync + 'static,
    current: RwSignal<Option<String>>,
    sessions: RwSignal<Vec<SessionSummary>>,
    send: impl Fn() + Copy + Send + Sync + 'static,
    cancel: impl Fn() + Copy + Send + Sync + 'static,
    save_permission: impl Fn() + Copy + Send + Sync + 'static,
) -> impl IntoView {
    view! {
    <form
        on:submit=move |event| {
            event.prevent_default();
            send();
        }
        on:dragover=move |event: web_sys::DragEvent| {
            event.prevent_default();
        }
        on:drop=move |event: web_sys::DragEvent| {
            event.prevent_default();
            if let Some(files) = event.data_transfer().and_then(|data| data.files()) {
                read_attachment_files(files, attachments, attachment_next_id, attachment_note);
            }
        }
    >
        {move || (!attachment_note.get().is_empty()).then(|| view! {
            <p class="attachment-note" role="status">{move || attachment_note.get()}</p>
        })}
        {move || show_preset_menu().then(|| view! {
            <div class="preset-menu" role="listbox" aria-label="Mode">
                <div class="preset-menu-head">
                    <span>"Mode"</span>
                    <span class="preset-menu-hint">"type / to switch"</span>
                </div>
                <For
                    each=move || visible_presets.get()
                    key=|option| option.key
                    children=move |option| {
                        let option_key = option.key;
                        let active = move || preset.get() == option_key;
                        let selected = move || {
                            visible_presets
                                .get()
                                .get(preset_index.get())
                                .is_some_and(|entry| entry.key == option_key)
                        };
                        view! {
                            <button
                                type="button"
                                class="preset-option"
                                class:active=active
                                class:selected=selected
                                role="option"
                                aria-selected=move || active().to_string()
                                on:click=move |_| {
                                    preset.set(option_key.to_owned());
                                    save_permission();
                                    preset_menu_open.set(false);
                                    if prompt.get_untracked().starts_with('/') {
                                        prompt.set(String::new());
                                    }
                                    preset_index.set(0);
                                }
                            >
                                <span class="preset-option-icon"><Icon name=preset_icon(option_key) /></span>
                                <span class="preset-option-copy">
                                    <span class="preset-option-title">
                                        <strong>{option.label}</strong>
                                        <span class="preset-role">{option.role}</span>
                                    </span>
                                    <span class="preset-desc">{option.description}</span>
                                </span>
                                {move || active().then(|| view! { <Icon name="check" /> })}
                            </button>
                        }
                    }
                />
                {move || visible_presets.get().is_empty().then(|| view! {
                    <p class="preset-empty">"No matching mode"</p>
                })}
            </div>
        })}
        {move || access_menu_open.get().then(|| view! {
            <div class="access-menu" role="listbox" aria-label="Access level">
                <div class="preset-menu-head">
                    <span>"Access level"</span>
                    <span class="preset-menu-hint">
                        {move || format!("server: {}", access_label(&server_access.get()))}
                    </span>
                </div>
                {ACCESS_OPTIONS.into_iter().map(|option| {
                    let option_key = option.key;
                    let available = access_available(&server_access.get(), option_key);
                    let active = move || access.get() == option_key;
                    view! {
                        <button
                            type="button"
                            class="access-option"
                            class:active=active
                            class:disabled=!available
                            disabled=!available
                            role="option"
                            aria-selected=move || active().to_string()
                            title=if !available {
                                "Not available with this server permission mode"
                            } else if option.experimental {
                                "Experimental: a reviewer decides approvals automatically"
                            } else {
                                option.description
                            }
                            on:click=move |_| {
                                if !available {
                                    return;
                                }
                                if option_key == "danger_full" {
                                    full_access_ack.set(false);
                                    full_access_confirm.set(true);
                                    access_menu_open.set(false);
                                    return;
                                }
                                access.set(option_key.to_owned());
                                store_access(option_key);
                                save_permission();
                                access_menu_open.set(false);
                            }
                        >
                            <span class="preset-option-icon">
                                <Icon name=match option_key {
                                    "read_only" => "shield",
                                    "workspace_write" => "code",
                                    "danger_full" => "network",
                                    _ => "help",
                                } />
                            </span>
                            <span class="preset-option-copy">
                                <span class="preset-option-title">
                                    <strong>{option.label}</strong>
                                    {option.experimental.then(|| view! { <span class="exp-badge">"EXP"</span> })}
                                </span>
                                <span class="preset-desc">{option.description}</span>
                            </span>
                            {move || active().then(|| view! { <Icon name="check" /> })}
                        </button>
                    }
                }).collect_view()}
                <p class="access-note">
                    "Plan, Question and Orchestration run read-only; this level applies to Coding and delegated workers."
                </p>
            </div>
        })}
        {move || (!attachments.get().is_empty()).then(|| view! {
            <div class="attachment-strip">
                <For
                    each=move || attachments.get()
                    key=|attachment| attachment.id
                    children=move |attachment| {
                        let id = attachment.id;
                        let name = attachment.name.clone();
                        let is_image = attachment.media_type.starts_with("image/")
                            && !attachment.preview.is_empty();
                        let kind = dshr_attachment::kind_label(&attachment.media_type, &name);
                        let media = attachment.media_type.clone();
                        view! {
                            <div class="attachment-thumb" class:file=!is_image title=name.clone() data-media=media>
                                {is_image.then(|| view! {
                                    <img src=attachment.preview alt=name.clone() />
                                })}
                                {(!is_image).then(|| view! {
                                    <span class="attachment-file-icon"><Icon name="paperclip" /></span>
                                    <span class="attachment-file-copy">
                                        <span class="attachment-file-name">{name.clone()}</span>
                                        <span class="attachment-file-kind">{kind}</span>
                                    </span>
                                })}
                                <button
                                    type="button"
                                    title="Remove attachment"
                                    on:click=move |_| attachments.update(|list| list.retain(|item| item.id != id))
                                ><Icon name="x" /></button>
                            </div>
                        }
                    }
                />
            </div>
        })}
        <textarea
            rows="3"
            placeholder="Ask dshr… (type / for modes)"
            prop:value=move || prompt.get()
            on:input=move |event| {
                let value = event_target_value(&event);
                prompt.set(value.clone());
                if let Some(session) = current.get_untracked() {
                    save_draft(&session, &value);
                }
                preset_index.set(0);
                access_menu_open.set(false);
                if !value.starts_with('/') {
                    preset_menu_open.set(false);
                }
            }
            on:keydown=move |event: web_sys::KeyboardEvent| {
                if show_preset_menu() {
                    let options = visible_presets.get_untracked();
                    match event.key().as_str() {
                        "ArrowDown" => {
                            event.prevent_default();
                            preset_index.update(|index| {
                                *index = (*index + 1) % options.len().max(1);
                            });
                            return;
                        }
                        "ArrowUp" => {
                            event.prevent_default();
                            preset_index.update(|index| {
                                *index = if *index == 0 {
                                    options.len().saturating_sub(1)
                                } else {
                                    *index - 1
                                };
                            });
                            return;
                        }
                        "Escape" => {
                            event.prevent_default();
                            preset_menu_open.set(false);
                            if slash_query.get_untracked().is_some() {
                                prompt.set(String::new());
                            }
                            return;
                        }
                        "Enter" if !options.is_empty() => {
                            event.prevent_default();
                            let option = options[preset_index.get_untracked().min(options.len() - 1)];
                            preset.set(option.key.to_owned());
                            save_permission();
                            preset_menu_open.set(false);
                            if prompt.get_untracked().starts_with('/') {
                                prompt.set(String::new());
                            }
                            preset_index.set(0);
                            return;
                        }
                        _ => {}
                    }
                }
                if event.key() == "Enter"
                    && sends_on_enter(
                        enter_to_send.get_untracked(),
                        event.shift_key(),
                        event.meta_key(),
                        event.ctrl_key(),
                        event.is_composing(),
                    )
                {
                    event.prevent_default();
                    send();
                }
            }
            on:paste=move |event: web_sys::ClipboardEvent| {
                if let Some(data) = event.clipboard_data()
                    && let Some(files) = data.files()
                    && files.length() > 0
                {
                    event.prevent_default();
                    read_attachment_files(
                        files,
                        attachments,
                        attachment_next_id,
                        attachment_note,
                    );
                }
            }
        ></textarea>
        <div class="row">
            {move || providers.get().iter().any(|provider| !provider.models.is_empty()).then(|| view! {
                <select
                    class="composer-model"
                    prop:value=move || {
                        let active = active_model.get();
                        format!("{}|{}", active.provider, active.model)
                    }
                    on:change=move |event| {
                        let choice = event_target_value(&event);
                        let Some((provider, model)) = choice.split_once('|') else {
                            return;
                        };
                        let provider = provider.to_owned();
                        let model = model.to_owned();
                        let value = token.get_untracked();
                        if value.is_empty() {
                            return;
                        }
                        spawn_local(async move {
                            let body = serde_json::json!({
                                "provider": provider,
                                "model": model,
                            });
                            match post_json::<Value>("/v1/config/model", &value, &body)
                                .await
                            {
                                Ok(_) => {
                                    active_model.update(|active| {
                                        active.provider = provider;
                                        active.model = model;
                                        active.reasoning_effort = None;
                                    });
                                    status.set("model updated".into());
                                }
                                Err(error) => {
                                    status.set(format!("error: {error}"));
                                }
                            }
                        });
                    }
                >
                    {providers.get().into_iter().map(|provider| {
                        let provider_id = provider.id.clone();
                        let label = provider.display_name.clone();
                        view! {
                            <optgroup label=label>
                                {provider.models.into_iter().map(|model| {
                                    let value = format!("{}|{}", provider_id, model.id);
                                    let label = model.name.unwrap_or_else(|| model.id.clone());
                                    view! { <option value=value>{label}</option> }
                                }).collect_view()}
                            </optgroup>
                        }
                    }).collect_view()}
                </select>
            })}
            {move || {
                let state = usage.get();
                let window = context_window.get();
                let used = state.last_input_tokens;
                current.get()?;
                let percent = window
                    .filter(|window| *window > 0)
                    .map(|window| ((used as f64 / window as f64) * 100.0).min(100.0))
                    .unwrap_or(0.0);
                let label = match window {
                    Some(window) => format!("{} / {}", format_tokens(used), format_tokens(window)),
                    None => format!("{} ctx", format_tokens(used)),
                };
                let title = format!(
                    "Context: {} input / {} output tokens · {} steps",
                    state.input_tokens,
                    state.output_tokens,
                    state.steps,
                );
                Some(view! {
                    <div class="context-meter" title=title>
                        <span class="context-track">
                            <span class="context-fill" style=format!("width: {percent:.1}%")></span>
                        </span>
                        <span>{label}</span>
                    </div>
                })
            }}
            <label class="attach-button" title="Attach image">
                <Icon name="paperclip" />
                <input
                    type="file"
                    accept="image/*,.pdf,.txt,.md,.markdown,.json,.jsonl,.csv,.tsv,.xml,.yaml,.yml,.toml,.log,.ini,.cfg,.conf,.rs,.py,.js,.ts,.tsx,.go,.java,.rb,.sh,.sql,.html,.css,.tex"
                    multiple
                    on:change=move |event: web_sys::Event| {
                        if let Some(input) = event
                            .target()
                            .and_then(|target| target.dyn_into::<web_sys::HtmlInputElement>().ok())
                        {
                            if let Some(files) = input.files() {
                                read_attachment_files(files, attachments, attachment_next_id, attachment_note);
                            }
                            input.set_value("");
                        }
                    }
                />
            </label>
            <button
                type="button"
                class="preset-chip"
                title="Turn mode"
                on:click=move |_| {
                    preset_menu_open.update(|open| *open = !*open);
                    access_menu_open.set(false);
                    preset_index.set(0);
                }
            >
                <Icon name="shield" />
                <span>{move || preset_label(&preset.get())}</span>
                <span class="preset-chip-role">{move || preset_role(&preset.get())}</span>
                <Icon name="chevron-down" />
            </button>
            <button
                type="button"
                class="access-chip"
                title="Access level"
                on:click=move |_| {
                    access_menu_open.update(|open| *open = !*open);
                    preset_menu_open.set(false);
                    if prompt.get_untracked().starts_with('/') {
                        prompt.set(String::new());
                    }
                }
            >
                <Icon name="shield" />
                <span>{move || access_label(&access.get())}</span>
                <Icon name="chevron-down" />
            </button>
            {move || busy.get().then(|| view! {
                <span class="composer-working" title="Model is working" aria-live="polite">
                    <span class="working-infinity">"∞"</span>
                    <span>"Working"</span>
                </span>
            })}
            <button
                type="submit"
                title=move || if busy.get() { "Queue message" } else { "Send" }
            >{move || if busy.get() { "Queue" } else { "Send" }}</button>
            <button type="button" on:click=move |_| cancel()>"Cancel"</button>
            {move || {
                let session_id = current.get();
                let session = sessions.get().into_iter().find(|summary| {
                    Some(&summary.id) == session_id.as_ref()
                });
                let owner = serde_json::json!({
                    "sessionId": session_id,
                    "session": session.map(|summary| serde_json::json!({
                        "id": summary.id,
                        "model": summary.model,
                        "turns": summary.turns,
                    })),
                    "pendingInteraction": null,
                })
                .to_string();
                view! {
                    <SlotRegion region="composer.actions" owner_props=owner.clone() />
                    <SlotRegion region="composer.chain" owner_props=owner />
                }
            }}
        </div>
    </form>
    }
}

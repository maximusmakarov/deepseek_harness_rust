//! Editor panel of the Models section: the provider card, its retry/options
//! blocks, the model list and the "add model" picker.
//!
//! Extracted from the Models view; the panel reads the draft from `editing` and
//! writes every change back into it, so the parent keeps only the signals.

use dshr_i18n::{Lang, ModelsLabels};

use super::retry_editor::RetryEditor;

use super::*;

#[component]
pub(crate) fn EditorPanel(
    editing: RwSignal<Option<ProviderDraft>>,
    labels: Signal<ModelsLabels>,
    lang: RwSignal<Lang>,
    snapshot: RwSignal<Option<ModelsSnapshot>>,
    card_error: RwSignal<String>,
    candidates: RwSignal<Option<Vec<DiscoveredModel>>>,
    candidate_checked: RwSignal<std::collections::BTreeSet<String>>,
    candidate_filter: RwSignal<String>,
    confirm: RwSignal<Option<ConfirmAction>>,
    api_key_visible: RwSignal<bool>,
    retry_code_input: RwSignal<String>,
    retry_backoff_open: RwSignal<bool>,
    busy: RwSignal<bool>,
    discovering: RwSignal<bool>,
    expanded_models: RwSignal<std::collections::BTreeSet<u64>>,
    drag_index: RwSignal<Option<usize>>,
    activate: Callback<(String, String, Option<String>)>,
    apply_candidates: Callback<()>,
    discover: Callback<()>,
    load: Callback<()>,
    save: Callback<()>,
    add_retry_code: Callback<()>,
) -> impl IntoView {
    let activate = move |provider: String, model: String, effort: Option<String>| {
        activate.run((provider, model, effort))
    };
    let apply_candidates = move || apply_candidates.run(());
    let discover = move || discover.run(());
    let load = move || load.run(());
    let save = move || save.run(());
    let add_retry_code = move || add_retry_code.run(());

    move || {
        let Some(draft) = editing.get() else {
            return view! { <span></span> }.into_any();
        };
        let custom = draft.custom;
        let declared = draft.declared;
        let editor_id = draft.id.clone();
        let header_name = if custom {
            if draft.display_name.trim().is_empty() {
                labels.get().new_custom_provider.to_owned()
            } else {
                draft.display_name.clone()
            }
        } else {
            draft.display_name.clone()
        };
        let header_tag = if declared {
            "custom".to_owned()
        } else {
            draft.id.clone()
        };
        let protocol = draft.protocol.clone();
        let default_base = if declared {
            if protocol == "anthropic-messages" {
                "https://gateway.example".to_owned()
            } else {
                "https://gateway.example/v1".to_owned()
            }
        } else {
            draft.default_base_url.clone().unwrap_or_default()
        };
        let default_key = draft.default_api_key_env.clone().unwrap_or_default();
        let fallback_key = default_key.clone();
        view! {
                    <div class="models-row models-editor-card" data-provider=editor_id.clone()>
                        <div class="models-row-head">
                            <span class="models-name">{header_name}</span>
                            <span class="models-tag">{header_tag}</span>
                            <span class="models-tag">{protocol_label(&protocol, lang.get_untracked())}</span>
                            <span class="models-actions">
                                <button on:click=move |_| {
                                editing.set(None);
                                card_error.set(String::new());
                                candidates.set(None);
                                candidate_checked.set(std::collections::BTreeSet::new());
                                confirm.set(None);
                                load();
                            }>{move || labels.get().cancel}</button>
                            </span>
                        </div>
                        {move || (!card_error.get().is_empty()).then(|| view! {
                            <p class="models-error" role="alert">{move || card_error.get()}</p>
                        })}
                        {custom.then(|| view! {
                            <div class="models-field">
                                <label>{move || labels.get().provider_id}</label>
                                <input
                                    placeholder="acme-gateway"
                                    prop:value=move || editing.get().map(|draft| draft.id).unwrap_or_default()
                                    on:input=move |event| {
                                        let value = event_target_value(&event);
                                        editing.update(|draft| { if let Some(draft) = draft { draft.id = value; } });
                                    }
                                />
                                <span class="tool">{move || labels.get().fixed_after_creation}</span>
                            </div>
                        })}
                        {declared.then(|| view! {
                            <div class="models-field">
                                <label>{move || labels.get().display_name}</label>
                                <input
                                    placeholder=move || labels.get().optional
                                    prop:value=move || editing.get().map(|draft| draft.display_name).unwrap_or_default()
                                    on:input=move |event| {
                                        let value = event_target_value(&event);
                                        editing.update(|draft| { if let Some(draft) = draft { draft.display_name = value; } });
                                    }
                                />
                            </div>
                            <div class="models-field">
                                <label>{move || labels.get().protocol}</label>
                                <select
                                    prop:value=move || editing.get().map(|draft| draft.protocol).unwrap_or_default()
                                    on:change=move |event| {
                                        let value = event_target_value(&event);
                                        editing.update(|draft| { if let Some(draft) = draft { draft.protocol = value; } });
                                    }
                                >
                                    <option value="openai-chat">{move || labels.get().openai_chat_completions}</option>
                                    <option value="anthropic-messages">{move || labels.get().anthropic_messages}</option>
                                </select>
                            </div>
                        })}
                        <details class="models-advanced" open>
                            <summary>{move || labels.get().customized_settings}</summary>
                        <div class="models-field">
                            <label>{move || labels.get().base_url}</label>
                            <input
                                placeholder=default_base
                                prop:value=move || editing.get().map(|draft| draft.base_url).unwrap_or_default()
                                on:input=move |event| {
                                    let value = event_target_value(&event);
                                    editing.update(|draft| { if let Some(draft) = draft { draft.base_url = value; } });
                                }
                            />
                        </div>
                        <div class="models-field">
                            <label>{move || labels.get().key_reference}</label>
                            <p class="tool">{move || {
                                let Some(draft) = editing.get() else {
                                    return String::new();
                                };
                                let reference = if !draft.api_key_env.trim().is_empty() {
                                    draft.api_key_env.clone()
                                } else if !default_key.trim().is_empty() {
                                    default_key.clone()
                                } else {
                                    derive_key_ref(&draft.id)
                                };
                                lang.get_untracked().models_key_reference(
                                    &reference,
                                    &draft.key_reference_source,
                                )
                            }}</p>
                            <p class="tool">{move || {
                                let Some(draft) = editing.get() else {
                                    return String::new();
                                };
                                let reference = if !draft.api_key_env.trim().is_empty() {
                                    draft.api_key_env.clone()
                                } else if !fallback_key.trim().is_empty() {
                                    fallback_key.clone()
                                } else {
                                    derive_key_ref(&draft.id)
                                };
                                let fallbacks = fallback_env(&draft.protocol, &reference);
                                if fallbacks.is_empty() {
                                    String::new()
                                } else {
                                    lang.get_untracked().models_key_fallbacks(&fallbacks.join(", "))
                                }
                            }}</p>
                            <span class="tool">{move || labels.get().value_lives_in_credentials}</span>
                        </div>
                        {move || {
                            let Some(draft) = editing.get() else {
                                return view! { <span></span> }.into_any();
                            };
                            let current = lang.get_untracked();
                            let placeholder = if draft.api_key_saved {
                                current.models_saved_bare(&draft.api_key_mask.clone().unwrap_or_default())
                            } else {
                                current.models_labels().not_configured.to_owned()
                            };
                            let status = if draft.api_key_removal {
                                current.models_labels().key_will_remove.to_owned()
                            } else if draft.api_key_saved {
                                current.models_saved_env_wins(
                                    &draft.api_key_mask.clone().unwrap_or_default(),
                                    &draft.api_key_source.clone().unwrap_or_default(),
                                )
                            } else if draft.api_key.trim().is_empty() {
                                current.models_labels().no_saved_key.to_owned()
                            } else {
                                String::new()
                            };
                            let typed = !draft.api_key.is_empty();
                            view! {
                                <div class="models-field">
                                    <label>{move || labels.get().api_key}</label>
                                    <input
                                        type=move || if api_key_visible.get() { "text" } else { "password" }
                                        placeholder=placeholder
                                        autocomplete="new-password"
                                        prop:value=move || editing.get().map(|draft| draft.api_key).unwrap_or_default()
                                        on:input=move |event| {
                                            let value = event_target_value(&event);
                                            editing.update(|draft| {
                                                if let Some(draft) = draft {
                                                    draft.api_key = value.clone();
                                                    if value.is_empty() {
                                                        if draft.api_key_saved {
                                                            draft.api_key_removal = true;
                                                        }
                                                    } else {
                                                        draft.api_key_removal = false;
                                                    }
                                                }
                                            });
                                        }
                                        on:keydown=move |event| {
                                            let stage_removal = matches!(event.key().as_str(), "Backspace" | "Delete");
                                            if stage_removal {
                                                let saved = editing
                                                    .get_untracked()
                                                    .is_some_and(|draft| draft.api_key_saved && draft.api_key.is_empty());
                                                if saved {
                                                    event.prevent_default();
                                                    editing.update(|draft| {
                                                        if let Some(draft) = draft {
                                                            draft.api_key_removal = true;
                                                        }
                                                    });
                                                }
                                            }
                                        }
                                        on:copy=move |event| {
                                            let saved = editing
                                                .get_untracked()
                                                .is_some_and(|draft| draft.api_key_saved && draft.api_key.is_empty());
                                            if saved {
                                                event.prevent_default();
                                            }
                                        }
                                        on:cut=move |event| {
                                            let saved = editing
                                                .get_untracked()
                                                .is_some_and(|draft| draft.api_key_saved && draft.api_key.is_empty());
                                            if saved {
                                                event.prevent_default();
                                            }
                                        }
                                    />
                                    {typed.then(|| view! {
                                        <button
                                            type="button"
                                            on:click=move |_| api_key_visible.update(|visible| *visible = !*visible)
                                        >
                                            {move || if api_key_visible.get() { labels.get().hide } else { labels.get().show }}
                                        </button>
                                    })}
                                </div>
                                <p class="tool">{status}</p>
                                {draft.api_key_saved.then(|| view! {
                                    <p class="tool">{move || current.models_labels().key_remove_hint}</p>
                                })}
                                {draft.missing_variable.clone().map(|reference| view! {
                                    <p class="tool warning">{current.models_key_missing(&reference)}</p>
                                })}
                            }.into_any()
                        }}
                        <div class="models-retry">
                            <details>
                                <summary>
                                    <span>{move || labels.get().retry_policy}</span>
                                    <span class="models-tag">
                                        {move || editing.get()
                                            .and_then(|draft| draft.retry)
                                            .map(|retry| retry.mode)
                                            .unwrap_or_else(|| RETRY_INHERITED_MODE.to_owned())}
                                    </span>
                                </summary>
                                <p class="tool">{move || labels.get().retry_inherit_hint}</p>
                                <RetryEditor
                                    editing=editing
                                    lang=lang
                                    labels=labels
                                    retry_code_input=retry_code_input
                                    retry_backoff_open=retry_backoff_open
                                    add_retry_code=Callback::new(move |_: ()| add_retry_code())
                                />
                            </details>
                        </div>
                        </details>
                        <details class="models-options" open>
                            <summary>{move || labels.get().model_options}</summary>
                        <div class="models-models-head">
                            <strong>{move || labels.get().models}</strong>
                            <button
                                on:click=move |_| discover()
                                disabled=move || busy.get() || discovering.get() || editing.get().is_some_and(|draft| draft.api_key_removal)
                            >
                                {move || if discovering.get() { labels.get().fetching } else { labels.get().fetch_available }}
                            </button>
                            <span class="tool">
                                {if declared {
                                    labels.get().custom_needs_one_model
                                } else {
                                    labels.get().empty_list_inherits
                                }}
                            </span>
                        </div>
                        {move || {
                            let Some(list) = candidates.get() else {
                                return view! { <span></span> }.into_any();
                            };
                            let filter = candidate_filter.get().to_lowercase();
                            let visible: Vec<DiscoveredModel> = list
                                .into_iter()
                                .filter(|model| {
                                    filter.is_empty()
                                        || model.id.to_lowercase().contains(&filter)
                                        || model.name.to_lowercase().contains(&filter)
                                })
                                .collect();
                            let checked_set = candidate_checked.get();
                            view! {
                                <div class="models-picker">
                                    <div class="models-picker-head">
                                        <strong>{lang.get_untracked().models_available_count(visible.len())}</strong>
                                        <input
                                            placeholder=move || labels.get().filter_models
                                            prop:value=move || candidate_filter.get()
                                            on:input=move |event| candidate_filter.set(event_target_value(&event))
                                        />
                                        <button on:click=move |_| {
                                            let ids = candidates.get_untracked().unwrap_or_default()
                                                .into_iter().map(|model| model.id).collect();
                                            candidate_checked.set(ids);
                                        }>{move || labels.get().select_all}</button>
                                        <button on:click=move |_| candidate_checked.set(std::collections::BTreeSet::new())>{move || labels.get().deselect_all}</button>
                                    </div>
                                    <div class="models-candidates">
                                        {visible.into_iter().map(|candidate| {
                                            let id = candidate.id.clone();
                                            let label = id.clone();
                                            let checked = checked_set.contains(&id);
                                            view! {
                                                <label class="models-check models-candidate">
                                                    <input
                                                        type="checkbox"
                                                        prop:checked=checked
                                                        on:change=move |event| {
                                                            let checked = event_target_checked(&event);
                                                            let id = id.clone();
                                                            candidate_checked.update(|set| {
                                                                if checked {
                                                                    set.insert(id.clone());
                                                                } else {
                                                                    set.remove(&id);
                                                                }
                                                            });
                                                        }
                                                    />
                                                    <span class="model-id">{label}</span>
                                                    <span class="tool">{candidate.name}</span>
                                                </label>
                                            }
                                        }).collect_view()}
                                    </div>
                                    <div class="row">
                                        <button on:click=move |_| apply_candidates()>{move || labels.get().update_list}</button>
                                        <button on:click=move |_| {
                                            candidates.set(None);
                                            candidate_checked.set(std::collections::BTreeSet::new());
                                        }>{move || labels.get().cancel}</button>
                                    </div>
                                </div>
                            }.into_any()
                        }}
                        <div class="models-model-list">
                            {move || {
                                let Some(draft) = editing.get() else {
                                    return view! { <span></span> }.into_any();
                                };
                                let custom = draft.custom;
                                let provider_name = if draft.display_name.trim().is_empty() {
                                    draft.id.clone()
                                } else {
                                    draft.display_name.clone()
                                };
                                let expanded_set = expanded_models.get();
                                // Duplicate ids are called out on the row before
                                // the user presses Save.
                                let mut counts = std::collections::BTreeMap::<String, usize>::new();
                                for model in &draft.models {
                                    let id = model.id.trim();
                                    if !id.is_empty() {
                                        *counts.entry(id.to_owned()).or_default() += 1;
                                    }
                                }
                                draft.models.iter().enumerate().map(|(index, model)| {
                                    let model_key = model.key;
                                    let expanded = expanded_set.contains(&model_key);
                                    let id_value = model.id.clone();
                                    let name_value = model.name.clone();
                                    let context_value = model.context_window.clone();
                                    let output_value = model.max_tokens.clone();
                                    let types = display_input(model);
                                    let text = types.text;
                                    let image = types.image;
                                    let model_id_for_use = model.id.clone();
                                    let provider_for_use = draft.id.clone();
                                    let provider_name = provider_name.clone();
                                    let model_for_remove = model_id_for_use.clone();
                                    let can_use = !custom && !model_id_for_use.trim().is_empty();
                                    let duplicate = counts
                                        .get(model.id.trim())
                                        .is_some_and(|count| *count > 1);
                                    let reasoning_on = reasoning_enabled(&model.reasoning_efforts);
                                    let level_rows = ordered_reasoning_entries(&model.reasoning_efforts);
                                    let toggle = move |_| {
                                        expanded_models.update(|set| {
                                            if !set.remove(&model_key) {
                                                set.insert(model_key);
                                            }
                                        });
                                    };
                                    view! {
                                        <div class="models-model-block" data-model-key=model_key.to_string()>
                                        <div class="models-model-row">
                                            <button
                                                class="models-drag"
                                                title=move || labels.get().reorder_model
                                                aria-label=move || labels.get().reorder_model
                                                draggable="true"
                                                on:dragstart=move |_| drag_index.set(Some(index))
                                                on:dragover=move |event| event.prevent_default()
                                                on:drop=move |event| {
                                                    event.prevent_default();
                                                    if let Some(from) = drag_index.get_untracked() {
                                                        editing.update(|draft| {
                                                            if let Some(draft) = draft {
                                                                move_model(&mut draft.models, from, index);
                                                            }
                                                        });
                                                    }
                                                    drag_index.set(None);
                                                }
                                                on:dragend=move |_| drag_index.set(None)
                                                on:keydown=move |event| {
                                                    let target = match event.key().as_str() {
                                                        "ArrowUp" if index > 0 => Some(index - 1),
                                                        "ArrowDown" => Some(index + 1),
                                                        _ => None,
                                                    };
                                                    if let Some(target) = target {
                                                        event.prevent_default();
                                                        editing.update(|draft| {
                                                            if let Some(draft) = draft
                                                                && target < draft.models.len()
                                                            {
                                                                move_model(&mut draft.models, index, target);
                                                            }
                                                        });
                                                    }
                                                }
                                            >"⋮⋮"</button>
                                            <button
                                                class="models-expand"
                                                aria-expanded=expanded
                                                title=move || if expanded { labels.get().collapse } else { labels.get().expand }
                                                on:click=toggle
                                            >{if expanded { "▾" } else { "▸" }}</button>
                                            <input
                                                class="model-id"
                                                placeholder=move || labels.get().model_id
                                                prop:value=id_value
                                                on:input=move |event| {
                                                    let value = event_target_value(&event);
                                                    editing.update(|draft| {
                                                        if let Some(draft) = draft
                                                            && let Some(model) = draft.models.get_mut(index)
                                                        {
                                                            model.id = value;
                                                        }
                                                    });
                                                }
                                            />
                                            <button
                                                title=move || labels.get().make_active
                                                disabled=move || busy.get() || !can_use
                                                on:click=move |_| {
                                                    // A level is declared per model, so switching
                                                    // resets it to the provider default.
                                                    activate(
                                                        provider_for_use.clone(),
                                                        model_id_for_use.clone(),
                                                        None,
                                                    );
                                                }
                                            >{move || labels.get().use_route}</button>
                                            <button
                                                title=move || labels.get().remove_row
                                                on:click=move |_| {
                                                    confirm.set(Some(ConfirmAction::Model {
                                                        name: provider_name.clone(),
                                                        index,
                                                        model_id: model_for_remove.clone(),
                                                    }));
                                                }
                                            >"×"</button>
                                        </div>
                                        {duplicate.then(|| view! {
                                            <p class="models-error">{labels.get().model_id_duplicate}</p>
                                        })}
                                        {expanded.then(|| view! {
                                            <div class="models-model-options">
                                                <div class="models-field">
                                                    <label>{move || labels.get().display_name}</label>
                                                    <input
                                                        class="model-name"
                                                        placeholder=move || labels.get().optional
                                                        prop:value=name_value
                                                        on:input=move |event| {
                                                            let value = event_target_value(&event);
                                                            editing.update(|draft| {
                                                                if let Some(draft) = draft
                                                                    && let Some(model) = draft.models.get_mut(index)
                                                                {
                                                                    model.name = value;
                                                                }
                                                            });
                                                        }
                                                    />
                                                </div>
                                                <div class="models-row-capacities">
                                                    <div class="models-field">
                                                        <label>{move || labels.get().context}</label>
                                                        <input
                                                            class="model-number"
                                                            placeholder="1M"
                                                            prop:value=context_value
                                                            on:input=move |event| {
                                                                let value = event_target_value(&event);
                                                                editing.update(|draft| {
                                                                    if let Some(draft) = draft
                                                                        && let Some(model) = draft.models.get_mut(index)
                                                                    {
                                                                        model.context_window = value;
                                                                    }
                                                                });
                                                            }
                                                        />
                                                    </div>
                                                    <div class="models-field">
                                                        <label>{move || labels.get().max_out}</label>
                                                        <input
                                                            class="model-number"
                                                            placeholder="128K"
                                                            prop:value=output_value
                                                            on:input=move |event| {
                                                                let value = event_target_value(&event);
                                                                editing.update(|draft| {
                                                                    if let Some(draft) = draft
                                                                        && let Some(model) = draft.models.get_mut(index)
                                                                    {
                                                                        model.max_tokens = value;
                                                                    }
                                                                });
                                                            }
                                                        />
                                                    </div>
                                                </div>
                                                <div class="models-field">
                                                    <label>{move || labels.get().input_types}</label>
                                                    <div class="models-inputs">
                                                        <label class="models-check">
                                                            <input
                                                                type="checkbox"
                                                                prop:checked=text
                                                                on:change=move |event| {
                                                                    let checked = event_target_checked(&event);
                                                                    let mut next = types;
                                                                    next.text = checked;
                                                                    if !next.empty() {
                                                                        editing.update(|draft| {
                                                                            if let Some(draft) = draft
                                                                                && let Some(model) = draft.models.get_mut(index)
                                                                            {
                                                                                model.input = Some(next);
                                                                            }
                                                                        });
                                                                    }
                                                                }
                                                            />
                                                            "text"
                                                        </label>
                                                        <label class="models-check">
                                                            <input
                                                                type="checkbox"
                                                                prop:checked=image
                                                                on:change=move |event| {
                                                                    let checked = event_target_checked(&event);
                                                                    let mut next = types;
                                                                    next.image = checked;
                                                                    if !next.empty() {
                                                                        editing.update(|draft| {
                                                                            if let Some(draft) = draft
                                                                                && let Some(model) = draft.models.get_mut(index)
                                                                            {
                                                                                model.input = Some(next);
                                                                            }
                                                                        });
                                                                    }
                                                                }
                                                            />
                                                            "image"
                                                        </label>
                                                        <span class="tool">{move || labels.get().input_inherited}</span>
                                                    </div>
                                                </div>
                                                <div class="models-reasoning">
                                                    <label class="models-check">
                                                        <input
                                                            type="checkbox"
                                                            prop:checked=reasoning_on
                                                            on:change=move |event| {
                                                                let checked = event_target_checked(&event);
                                                                let seed = snapshot.get_untracked();
                                                                editing.update(|draft| {
                                                                    if let Some(draft) = draft
                                                                        && let Some(model) = draft.models.get_mut(index)
                                                                    {
                                                                        let route = draft.id.clone();
                                                                        model.reasoning_efforts = Some(if checked {
                                                                            reasoning_seed(
                                                                                seed.as_ref(),
                                                                                &route,
                                                                                &model.id,
                                                                            )
                                                                        } else {
                                                                            json!(false)
                                                                        });
                                                                    }
                                                                });
                                                            }
                                                        />
                                                        {move || labels.get().reasoning_levels}
                                                    </label>
                                                    {reasoning_on.then(|| view! {
                                                        <div class="models-levels">
                                                            {level_rows.iter().enumerate().map(|(level_index, (level, value))| {
                                                                let level_value = level.clone();
                                                                let api_value = value.clone();
                                                                let old_level = level.clone();
                                                                let old_value = value.clone();
                                                                let off = level == "off";
                                                                view! {
                                                                    <div class="models-level-row">
                                                                        <select
                                                                            prop:value=level_value
                                                                            on:change=move |event| {
                                                                                let selected = event_target_value(&event);
                                                                                editing.update(|draft| {
                                                                                    if let Some(draft) = draft
                                                                                        && let Some(model) = draft.models.get_mut(index)
                                                                                    {
                                                                                        let mut rows = ordered_reasoning_entries(&model.reasoning_efforts);
                                                                                        let duplicate = rows.iter().enumerate().any(|(position, (used, _))| position != level_index && *used == selected);
                                                                                        if !duplicate && let Some(row) = rows.get_mut(level_index) {
                                                                                            let value = reasoning_value_after_change(&old_level, &old_value, &selected);
                                                                                            row.0 = selected;
                                                                                            row.1 = value;
                                                                                        }
                                                                                        let original = model.reasoning_efforts.clone();
                                                                                        model.reasoning_efforts = Some(reasoning_object_with(&rows, &original));
                                                                                    }
                                                                                });
                                                                            }
                                                                        >
                                                                            {REASONING_LEVELS.iter().map(|choice| view! { <option value=*choice>{*choice}</option> }).collect_view()}
                                                                        </select>
                                                                        <input
                                                                            placeholder=move || labels.get().api_value
                                                                            disabled=off
                                                                            prop:value=api_value
                                                                            on:input=move |event| {
                                                                                let value = event_target_value(&event);
                                                                                editing.update(|draft| {
                                                                                    if let Some(draft) = draft
                                                                                        && let Some(model) = draft.models.get_mut(index)
                                                                                    {
                                                                                        let mut rows = ordered_reasoning_entries(&model.reasoning_efforts);
                                                                                        if let Some(row) = rows.get_mut(level_index) {
                                                                                            row.1 = value;
                                                                                        }
                                                                                        let original = model.reasoning_efforts.clone();
                                                                                        model.reasoning_efforts = Some(reasoning_object_with(&rows, &original));
                                                                                    }
                                                                                });
                                                                            }
                                                                        />
                                                                        <button on:click=move |_| {
                                                                            editing.update(|draft| {
                                                                                if let Some(draft) = draft
                                                                                    && let Some(model) = draft.models.get_mut(index)
                                                                                {
                                                                                    let mut rows = ordered_reasoning_entries(&model.reasoning_efforts);
                                                                                    if level_index < rows.len() {
                                                                                        let _ = rows.remove(level_index);
                                                                                    }
                                                                                    let original = model.reasoning_efforts.clone();
                                                                                    model.reasoning_efforts = Some(reasoning_object_with(&rows, &original));
                                                                                }
                                                                            });
                                                                        }>"×"</button>
                                                                    </div>
                                                                }
                                                            }).collect_view()}
                                                            <div class="row">
                                                                <button on:click=move |_| {
                                                                    editing.update(|draft| {
                                                                        if let Some(draft) = draft
                                                                            && let Some(model) = draft.models.get_mut(index)
                                                                        {
                                                                            let mut rows = ordered_reasoning_entries(&model.reasoning_efforts);
                                                                            if let Some(level) = REASONING_LEVELS.iter().find(|candidate| !rows.iter().any(|(used, _)| used == *candidate)) {
                                                                                rows.push(((*level).to_owned(), (*level).to_owned()));
                                                                            }
                                                                            let original = model.reasoning_efforts.clone();
                                                                            model.reasoning_efforts = Some(reasoning_object_with(&rows, &original));
                                                                        }
                                                                    });
                                                                }>{move || labels.get().add_level}</button>
                                                                {level_rows.is_empty().then(|| view! { <span class="tool">{move || labels.get().at_least_one_level}</span> })}
                                                            </div>
                                                        </div>
                                                    })}
                                                </div>
                                            </div>
                                        })}
                                        </div>
                                    }
                                }).collect_view().into_any()
                            }}
                        </div>
                        <div class="row">
                            <button on:click=move |_| {
                                editing.update(|draft| {
                                    if let Some(draft) = draft {
                                        draft.models.push(ModelDraft {
                                            key: next_model_key(),
                                            id: String::new(),
                                            name: String::new(),
                                            context_window: String::new(),
                                            max_tokens: String::new(),
                                            input: None,
                                            input_default: Vec::new(),
                                            reasoning_efforts: None,
                                        });
                                    }
                                });
                            }>{move || labels.get().add_model}</button>
                            {move || (!editing.get().is_some_and(|draft| draft.declared)).then(|| view! {
                                <button on:click=move |_| {
                                    editing.update(|draft| { if let Some(draft) = draft { draft.models.clear(); } });
                                }>{move || labels.get().restore_catalog}</button>
                            })}
                        </div>
                        </details>
                        <div class="row">
                            <button
                                class="primary"
                                on:click=move |_| save()
                                disabled=move || busy.get() || editing.get().is_some_and(|draft| {
                                    draft.retry.as_ref().is_some_and(|retry| {
                                        retry_validation(retry, lang.get_untracked()).is_err()
                                    })
                                })
                            >{move || labels.get().save}</button>
                            <button on:click=move |_| {
                                editing.set(None);
                                candidates.set(None);
                                candidate_checked.set(std::collections::BTreeSet::new());
                                confirm.set(None);
                                load();
                            }>{move || labels.get().cancel}</button>
                        </div>
                    </div>
                }.into_any()
    }
}

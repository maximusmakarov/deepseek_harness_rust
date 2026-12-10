//! The Models settings section view.
//!
//! One card per provider from the catalog and the stored profiles, a model list
//! with capacities/input types, reasoning and retry editors, and the live
//! provider feed. State and request bodies live in the parent module; this file
//! owns only the Leptos view.

use dshr_i18n::Lang;

use crate::SlotRegion;
use serde_json::{Value, json};
use wasm_bindgen::JsCast;
use wasm_bindgen_futures::spawn_local;
use web_sys::{EventSource, MessageEvent};

use super::*;

use super::editor_panel::EditorPanel;

#[component]
pub fn ModelsSettings(token: RwSignal<String>, lang: RwSignal<Lang>) -> impl IntoView {
    // Read the labels through the signal so a late `ui.language` reply re-renders
    // the tab instead of freezing the initial guess.
    let labels = Signal::derive(move || lang.get().models_labels());
    let snapshot = RwSignal::new(None::<ModelsSnapshot>);
    let error = RwSignal::new(String::new());
    // A failed live reload: the saved settings stay on disk and the old
    // provider keeps serving.
    let apply_error = RwSignal::new(String::new());
    let status = RwSignal::new(String::new());
    let busy = RwSignal::new(false);
    let editing = RwSignal::new(None::<ProviderDraft>);
    let confirm = RwSignal::new(None::<ConfirmAction>);
    let add_choice = RwSignal::new(String::new());
    let add_mode = RwSignal::new("catalog".to_owned());
    let add_open = RwSignal::new(false);
    let catalog_mounted = RwSignal::new(false);
    let custom_mounted = RwSignal::new(false);
    let candidates = RwSignal::new(None::<Vec<DiscoveredModel>>);
    let candidate_checked = RwSignal::new(std::collections::BTreeSet::<String>::new());
    let candidate_filter = RwSignal::new(String::new());
    let discovering = RwSignal::new(false);
    let api_key_visible = RwSignal::new(false);
    let card_error = RwSignal::new(String::new());
    let retry_code_input = RwSignal::new(String::new());
    let retry_backoff_open = RwSignal::new(false);
    let expanded_models = RwSignal::new(std::collections::BTreeSet::<u64>::new());
    let drag_index = RwSignal::new(None::<usize>);

    let open_draft = move |mut draft: ProviderDraft| {
        // The retry editor always works on a draft; all-empty fields still
        // serialize as `null`, so an untouched policy stays inherited.
        draft
            .retry
            .get_or_insert_with(|| RetryDraft::new(RETRY_INHERITED_MODE));
        retry_backoff_open.set(draft.retry.as_ref().is_some_and(|retry| {
            retry.initial_delay.is_some() || retry.max_delay.is_some() || retry.jitter.is_some()
        }));
        retry_code_input.set(String::new());
        expanded_models.set(std::collections::BTreeSet::new());
        drag_index.set(None);
        card_error.set(String::new());
        editing.set(Some(draft));
        candidates.set(None);
        candidate_checked.set(std::collections::BTreeSet::new());
        error.set(String::new());
    };

    let add_retry_code = move || {
        let code = retry_code_input.get_untracked().trim().to_owned();
        if code.is_empty() {
            return;
        }
        retry_code_input.set(String::new());
        editing.update(|draft| {
            if let Some(draft) = draft {
                let retry = draft
                    .retry
                    .get_or_insert_with(|| RetryDraft::new(RETRY_INHERITED_MODE));
                let mut codes = retry.effective_codes();
                if !codes.contains(&code) {
                    codes.push(code);
                }
                retry.codes = Some(codes);
            }
        });
    };

    let load = move || {
        let value = token.get_untracked();
        busy.set(true);
        spawn_local(async move {
            match send("GET", "/v1/config/providers", &value, None).await {
                Ok(answer) => match serde_json::from_value::<ModelsSnapshot>(answer) {
                    Ok(parsed) => {
                        snapshot.update(|current| {
                            *current = merge_snapshot(current.take(), parsed);
                        });
                        error.set(String::new());
                    }
                    Err(problem) => {
                        error.set(
                            lang.get_untracked()
                                .models_snapshot_error(&problem.to_string()),
                        );
                    }
                },
                Err(message) => error.set(message),
            }
            busy.set(false);
        });
    };
    Effect::new(move |_| load());

    // Live Models refresh: the server pushes a snapshot after every applied
    // write and after an external edit was reloaded. The open editor draft is
    // a separate signal, so a push never discards typed changes.
    MODELS_FEED.with(|slot| {
        if let Some((source, ..)) = slot.borrow_mut().take() {
            source.close();
        }
    });
    on_cleanup(|| {
        MODELS_FEED.with(|slot| {
            if let Some((source, ..)) = slot.borrow_mut().take() {
                source.close();
            }
        });
    });
    let feed_token = token.get_untracked();
    if !feed_token.is_empty() {
        let url = crate::events_url("/v1/config/providers/events", &feed_token);
        if let Ok(source) = EventSource::new(&url) {
            let on_providers =
                Closure::<dyn FnMut(MessageEvent)>::new(move |event: MessageEvent| {
                    let Some(data) = event.data().as_string() else {
                        return;
                    };
                    let Some(parsed) = parse_provider_snapshot(&data) else {
                        return;
                    };
                    snapshot.update(|current| {
                        *current = merge_snapshot(current.take(), parsed);
                    });
                    apply_error.set(String::new());
                });
            let on_apply_error =
                Closure::<dyn FnMut(MessageEvent)>::new(move |event: MessageEvent| {
                    let data = event.data().as_string().unwrap_or_default();
                    let message = serde_json::from_str::<Value>(&data)
                        .ok()
                        .and_then(|value| value["error"].as_str().map(str::to_owned))
                        .unwrap_or_else(|| labels.get().apply_failed.to_owned());
                    apply_error.set(message);
                });
            let on_resync = Closure::<dyn FnMut(MessageEvent)>::new(move |_event: MessageEvent| {
                load();
            });
            let _ = source.add_event_listener_with_callback(
                "providers",
                on_providers.as_ref().unchecked_ref(),
            );
            let _ = source.add_event_listener_with_callback(
                "apply_error",
                on_apply_error.as_ref().unchecked_ref(),
            );
            let _ = source
                .add_event_listener_with_callback("resync", on_resync.as_ref().unchecked_ref());
            MODELS_FEED.with(|slot| {
                *slot.borrow_mut() = Some((source, on_providers, on_apply_error, on_resync));
            });
        }
    }

    let save = move || {
        let Some(mut draft) = editing.get_untracked() else {
            return;
        };
        card_error.set(String::new());
        let revision = snapshot
            .get_untracked()
            .map(|value| value.revision)
            .unwrap_or_default();
        if draft.custom {
            if !valid_route(&draft.id) {
                card_error.set(
                    lang.get_untracked()
                        .models_labels()
                        .provider_id_format
                        .into(),
                );
                return;
            }
            let taken = snapshot
                .get_untracked()
                .is_some_and(|value| value.providers.iter().any(|row| row.id == draft.id));
            if taken {
                card_error.set(lang.get_untracked().models_provider_exists(&draft.id));
                return;
            }
        }
        if draft.declared {
            if draft.base_url.trim().is_empty() {
                card_error.set(
                    lang.get_untracked()
                        .models_labels()
                        .custom_needs_base_url
                        .into(),
                );
                return;
            }
            if draft.models.is_empty() {
                card_error.set(
                    lang.get_untracked()
                        .models_labels()
                        .custom_needs_model
                        .into(),
                );
                return;
            }
            if draft.models.iter().any(|model| model.id.trim().is_empty()) {
                card_error.set(
                    lang.get_untracked()
                        .models_labels()
                        .every_model_needs_id
                        .into(),
                );
                return;
            }
        }
        let typed_key = draft.api_key.trim().to_owned();
        if !typed_key.is_empty() && !valid_api_key(&typed_key) {
            card_error.set(
                lang.get_untracked()
                    .models_labels()
                    .key_invalid_format
                    .to_owned(),
            );
            return;
        }
        if !typed_key.is_empty() && draft.api_key_env.trim().is_empty() {
            draft.api_key_env = derive_key_ref(&draft.id);
        }
        let key_reference = draft.api_key_env.trim().to_owned();
        let removal = draft.api_key_removal && draft.api_key_saved;
        let mut body = match draft_body(&draft, lang.get_untracked()) {
            Ok(body) => body,
            Err(message) => {
                card_error.set(message);
                return;
            }
        };
        body["expected_revision"] = json!(revision);
        let value = token.get_untracked();
        let route = draft.id.clone();
        let credentials_revision = snapshot
            .get_untracked()
            .map(|value| value.credentials_revision)
            .unwrap_or_default();
        busy.set(true);
        spawn_local(async move {
            // The page-owned credential goes first on removal, mirroring the
            // provider delete: a failed settings write leaves a retryable gap,
            // not a key the page can no longer prove it owns.
            if removal {
                let path = format!(
                    "/v1/credentials/{key_reference}?expected_revision={credentials_revision}"
                );
                if let Err(failure) = send_with_status("DELETE", &path, &value, None).await {
                    if failure.status == 409 {
                        load();
                        card_error.set(
                            lang.get_untracked()
                                .models_conflict_reloaded(&failure.message),
                        );
                    } else {
                        card_error.set(failure.message);
                    }
                    busy.set(false);
                    return;
                }
                editing.update(|draft| {
                    if let Some(draft) = draft {
                        draft.api_key_saved = false;
                        draft.api_key_removal = false;
                        draft.api_key_mask = None;
                        draft.api_key_source = None;
                    }
                });
            }
            match send_with_status(
                "PUT",
                &format!("/v1/config/providers/{route}"),
                &value,
                Some(&body),
            )
            .await
            {
                Ok(answer) => {
                    if !removal && !typed_key.is_empty() {
                        let key_body = json!({
                            "value": typed_key,
                            "expected_revision": credentials_revision,
                        });
                        match send_with_status(
                            "PUT",
                            &format!("/v1/credentials/{key_reference}"),
                            &value,
                            Some(&key_body),
                        )
                        .await
                        {
                            Ok(answer) => set_apply_error(&apply_error, &answer),
                            Err(failure) => {
                                if failure.status == 409 {
                                    load();
                                    card_error.set(
                                        lang.get_untracked()
                                            .models_conflict_reloaded(&failure.message),
                                    );
                                } else {
                                    card_error.set(
                                        lang.get_untracked()
                                            .models_profile_saved_key_failed(&failure.message),
                                    );
                                }
                                load();
                                busy.set(false);
                                return;
                            }
                        }
                    } else {
                        set_apply_error(&apply_error, &answer);
                    }
                    busy.set(false);
                    status.set(lang.get_untracked().models_saved_route(&route));
                    // A `409` never reaches this branch: it keeps the draft
                    // open after reloading the newer revision.
                    editing.set(None);
                    candidates.set(None);
                    candidate_checked.set(std::collections::BTreeSet::new());
                    confirm.set(None);
                    error.set(String::new());
                    load();
                }
                Err(failure) => {
                    // A conflict means another tab (or an external edit) moved
                    // the revision: reload the snapshot and keep this draft so
                    // the user can save again against the new revision.
                    if failure.status == 409 {
                        load();
                        card_error.set(
                            lang.get_untracked()
                                .models_conflict_reloaded(&failure.message),
                        );
                    } else if removal {
                        card_error.set(
                            lang.get_untracked()
                                .models_key_removed_profile_failed(&failure.message),
                        );
                    } else {
                        card_error.set(failure.message);
                    }
                }
            }
            busy.set(false);
        });
    };

    let delete = move |route: String| {
        let revision = snapshot
            .get_untracked()
            .map(|value| value.revision)
            .unwrap_or_default();
        let value = token.get_untracked();
        busy.set(true);
        spawn_local(async move {
            let path = format!("/v1/config/providers/{route}?expected_revision={revision}");
            match send_with_status("DELETE", &path, &value, None).await {
                Ok(answer) => {
                    busy.set(false);
                    set_apply_error(&apply_error, &answer);
                    status.set(lang.get_untracked().models_route_removed(&route));
                    confirm.set(None);
                    error.set(String::new());
                    load();
                }
                Err(failure) => {
                    if failure.status == 409 {
                        load();
                        error.set(
                            lang.get_untracked()
                                .models_conflict_reloaded(&failure.message),
                        );
                    } else {
                        error.set(failure.message);
                    }
                }
            }
            busy.set(false);
        });
    };

    let activate = move |provider: String, model: String, reasoning_effort: Option<String>| {
        if model.is_empty() {
            error.set(lang.get_untracked().models_labels().no_models_yet.into());
            return;
        }
        let value = token.get_untracked();
        let body = ActiveRequest {
            provider: provider.clone(),
            model: model.clone(),
            reasoning_effort: reasoning_effort.clone(),
        };
        busy.set(true);
        spawn_local(async move {
            let body = serde_json::to_value(body).unwrap_or(Value::Null);
            match send_with_status("POST", "/v1/config/model", &value, Some(&body)).await {
                Ok(answer) => {
                    let current = lang.get_untracked();
                    set_apply_error(&apply_error, &answer);
                    let effort = reasoning_effort
                        .map(|level| current.models_reasoning_suffix(&level))
                        .unwrap_or_default();
                    busy.set(false);
                    status.set(current.models_active_route(&provider, &model, &effort));
                    error.set(String::new());
                    load();
                }
                Err(failure) => {
                    if failure.status == 409 {
                        load();
                        error.set(
                            lang.get_untracked()
                                .models_conflict_reloaded(&failure.message),
                        );
                    } else {
                        error.set(failure.message);
                    }
                }
            }
            busy.set(false);
        });
    };

    let discover = move || {
        let Some(draft) = editing.get_untracked() else {
            return;
        };
        let explicit = draft.base_url.trim().to_owned();
        let base_url = if explicit.is_empty() {
            draft.default_base_url.clone().unwrap_or_default()
        } else {
            explicit
        };
        if base_url.is_empty() {
            error.set(lang.get_untracked().models_labels().enter_base_url.into());
            return;
        }
        let reference = draft.api_key_env.trim().to_owned();
        let body = json!({
            "protocol": draft.protocol,
            "base_url": base_url,
            "api_key_env": (!reference.is_empty()).then_some(reference),
        });
        let value = token.get_untracked();
        discovering.set(true);
        spawn_local(async move {
            match send("POST", "/v1/config/providers/discover", &value, Some(&body)).await {
                Ok(answer) => match serde_json::from_value::<DiscoverResponse>(answer) {
                    Ok(response) => {
                        let configured: Vec<String> = editing
                            .get_untracked()
                            .map(|draft| {
                                draft
                                    .models
                                    .iter()
                                    .map(|model| model.id.clone())
                                    .filter(|id| !id.is_empty())
                                    .collect()
                            })
                            .unwrap_or_default();
                        let available: std::collections::BTreeSet<String> = response
                            .models
                            .iter()
                            .map(|model| model.id.clone())
                            .collect();
                        candidate_checked.set(if configured.is_empty() {
                            available
                        } else {
                            configured
                                .into_iter()
                                .filter(|id| available.contains(id))
                                .collect()
                        });
                        candidate_filter.set(String::new());
                        candidates.set(Some(response.models));
                        error.set(String::new());
                    }
                    Err(problem) => {
                        error.set(
                            lang.get_untracked()
                                .models_listing_error(&problem.to_string()),
                        );
                    }
                },
                Err(message) => error.set(message),
            }
            discovering.set(false);
        });
    };

    let apply_candidates = move || {
        let Some(list) = candidates.get_untracked() else {
            return;
        };
        let Some(mut draft) = editing.get_untracked() else {
            return;
        };
        let selected = candidate_checked.get_untracked();
        match merge_discovered(&draft.models, &list, &selected, lang.get_untracked()) {
            Ok(models) => draft.models = models,
            Err(message) => {
                error.set(message);
                return;
            }
        }
        editing.set(Some(draft));
        candidates.set(None);
        candidate_checked.set(std::collections::BTreeSet::new());
        candidate_filter.set(String::new());
    };

    // Catalog entries that are not configured yet; the add card offers only
    // those (a configured one opens through its row).
    let addable = move || -> Vec<CatalogEntry> {
        let Some(snapshot_value) = snapshot.get() else {
            return Vec::new();
        };
        let configured: std::collections::BTreeSet<String> = snapshot_value
            .providers
            .iter()
            .filter(|row| row.configured)
            .map(|row| row.id.clone())
            .collect();
        snapshot_value
            .catalog
            .into_iter()
            .filter(|entry| !configured.contains(&entry.id))
            .collect()
    };

    let add_catalog = move || {
        let choice = add_choice.get_untracked();
        let Some(entry) = snapshot
            .get_untracked()
            .and_then(|value| value.catalog.into_iter().find(|entry| entry.id == choice))
        else {
            return;
        };
        open_draft(ProviderDraft::from_catalog(&entry));
        add_open.set(false);
    };
    let add_custom = move || {
        open_draft(ProviderDraft::new_custom());
        add_open.set(false);
    };

    view! {
        <div class="models-section">
            <p class="tool">
                {move || snapshot.get().map(|value| {
                    let labels = labels.get();
                    if value.active.provider.is_empty() {
                        labels.no_active_provider.to_owned()
                    } else {
                        lang.get_untracked().models_active_route_line(
                            &value.active.provider,
                            &value.active.model,
                            &value.note,
                        )
                    }
                }).unwrap_or_default()}
            </p>
            {move || (!error.get().is_empty()).then(|| view! {
                <p class="models-error" role="alert">{move || error.get()}</p>
            })}
            {move || (!apply_error.get().is_empty()).then(|| view! {
                <p class="models-error" role="status">
                    <strong>{move || labels.get().apply_failed}</strong>
                    " · "
                    {move || apply_error.get()}
                </p>
            })}
            {move || {
                // The control belongs to the active model only: it edits the
                // stored selection in config.yaml, which the running server
                // resolves live.
                let selected = snapshot.get()?;
                let route = selected.active.provider.clone();
                let model = selected.active.model.clone();
                let row = selected.providers.iter().find(|row| row.id == route)?;
                let entry = row.models.iter().find(|entry| entry.id == model)?;
                let levels = offered_levels(
                    &reasoning_entries(&entry.reasoning_efforts)
                        .into_iter()
                        .map(|(level, _)| level)
                        .collect::<Vec<_>>(),
                );
                if levels.len() < 2 {
                    return None;
                }
                let current = selected.active.reasoning_effort.clone().unwrap_or_default();
                let label = entry.name.clone().unwrap_or_else(|| entry.id.clone());
                Some(view! {
                    <div class="models-field models-reasoning">
                        <label>{lang.get_untracked().models_effort_heading(&label)}</label>
                        <select
                            prop:value=current
                            on:change=move |event| {
                                let level = event_target_value(&event);
                                activate(
                                    route.clone(),
                                    model.clone(),
                                    Some(level).filter(|level| !level.is_empty()),
                                );
                            }
                            disabled=move || busy.get()
                        >
                            <option value="">{move || labels.get().provider_default}</option>
                            {levels.into_iter().map(|level| view! {
                                <option value=level.clone()>{level.clone()}</option>
                            }).collect_view()}
                        </select>
                    </div>
                })
            }}
            <ul class="models-rows">
                {move || {
                    let Some(snapshot_value) = snapshot.get() else {
                        return view! { <li class="tool">{move || labels.get().loading}</li> }.into_any();
                    };
                    let active_snapshot = snapshot_value.active.clone();
                    let active_model = active_snapshot.model.clone();
                    snapshot_value
                        .providers
                        .into_iter()
                        .map(|row| {
                            let card_id = row.id.clone();
                            let (dot_class, dot_label) = credential_dot(&row, lang.get_untracked());
                            let active = row.active;
                            let editable = row.editable;
                            let configured = row.configured;
                            let name = row.display_name.clone();
                            let route = row.id.clone();
                            let protocol = protocol_label(&row.protocol, lang.get_untracked());
                            let models_count = row.models.len();
                            let catalog_entry = snapshot_value
                                .catalog
                                .iter()
                                .find(|entry| entry.id == row.id)
                                .cloned();
                            let draft_for_edit = ProviderDraft::from_row(&row, catalog_entry.as_ref());
                            let first_model = row
                                .models
                                .first()
                                .map(|model| model.id.clone())
                                .unwrap_or_default();
                            let use_route = row.id.clone();
                            let use_model = if row.active {
                                active_model.clone()
                            } else {
                                first_model
                            };
                            let account = row.account;
                            let signed_in = row.signed_in;
                            let declared = row.declared;
                            let account_route = use_route.clone();
                            let account_model = use_model.clone();
                            let delete_id = row.id.clone();
                            let error_text = row.error.clone().unwrap_or_default();
                            // `entryKey = settingsNs = route`: a provider-card
                            // registration receives every row of the route it
                            // names, and the key domain stays the route id.
                            let slot_key = row.id.clone();
                            let slot_occurrence = row.id.clone();
                            let slot_context = json!({"provider": row.id.clone()}).to_string();
                            let slot_owner = provider_card_owner(&row).to_string();
                            view! {
                                <li class="models-row" data-provider=card_id.clone()>
                                    <div class="models-row-head">
                                        <span class=dot_class title=dot_label></span>
                                        <span class="models-name">{name.clone()}</span>
                                        <span class="models-tag">{route.clone()}</span>
                                        {active.then(|| view! { <span class="models-tag active">{move || labels.get().active_tag}</span> })}
                                        {(!configured).then(|| view! { <span class="models-tag">{move || labels.get().defaults_tag}</span> })}
                                        <span class="models-tag">{protocol}</span>
                                        {declared.then(|| view! { <span class="models-tag">{move || labels.get().declared_tag}</span> })}
                                        {row.models_from_profile.then(|| view! { <span class="models-tag">{move || labels.get().custom_list}</span> })}
                                        {account.then(|| view! {
                                            <span class="models-tag ok">
                                                {move || if signed_in { labels.get().signed_in } else { labels.get().not_configured }}
                                            </span>
                                        })}
                                        <span class="models-actions">
                                            {account.then(|| view! {
                                                <button
                                                    on:click=move |_| activate(account_route.clone(), account_model.clone(), None)
                                                    disabled=move || busy.get()
                                                >{move || labels.get().use_route}</button>
                                            })}
                                            {editable.then(|| view! {
                                                <button
                                                    on:click=move |_| open_draft(draft_for_edit.clone())
                                                    disabled=move || busy.get()
                                                >{move || labels.get().edit}</button>
                                                <button
                                                    on:click=move |_| activate(use_route.clone(), use_model.clone(), None)
                                                    disabled=move || busy.get()
                                                >{move || labels.get().use_route}</button>
                                            })}
                                            {row.removable.then(|| view! {
                                                <button
                                                    on:click=move |_| {
                                                        confirm.set(Some(ConfirmAction::Provider {
                                                            route: delete_id.clone(),
                                                            name: name.clone(),
                                                        }));
                                                    }
                                                    disabled=move || busy.get()
                                                >{move || labels.get().delete}</button>
                                            })}
                                        </span>
                                    </div>
                                    {(!error_text.is_empty()).then(|| view! {
                                        <p class="models-error">{error_text.clone()}</p>
                                    })}
                                    <p class="tool">
                                        {row.summary.clone()}
                                        {row.effective_base_url.as_ref().map(|url| format!(" · {url}"))}
                                        {lang.get_untracked().models_model_count(models_count)}
                                    </p>
                                    <SlotRegion
                                        region="settings.models.card"
                                        occurrence=slot_occurrence
                                        entry_key=slot_key
                                        context=slot_context
                                        owner_props=slot_owner
                                    />
                                </li>
                            }
                        })
                        .collect_view()
                        .into_any()
                }}
            </ul>

            <EditorPanel
                editing=editing
                labels=labels
                lang=lang
                snapshot=snapshot
                card_error=card_error
                candidates=candidates
                candidate_checked=candidate_checked
                candidate_filter=candidate_filter
                confirm=confirm
                api_key_visible=api_key_visible
                retry_code_input=retry_code_input
                retry_backoff_open=retry_backoff_open
                busy=busy
                discovering=discovering
                expanded_models=expanded_models
                drag_index=drag_index
                activate=Callback::new(move |(provider, model, effort): (String, String, Option<String>)| activate(provider, model, effort))
                apply_candidates=Callback::new(move |_: ()| apply_candidates())
                discover=Callback::new(move |_: ()| discover())
                load=Callback::new(move |_: ()| load())
                save=Callback::new(move |_: ()| save())
                add_retry_code=Callback::new(move |_: ()| add_retry_code())
            />

            <div class="row models-add">
                <button
                    class="primary"
                    on:click=move |_| {
                        add_open.set(true);
                        catalog_mounted.set(true);
                        let has_catalog = !addable().is_empty();
                        if !has_catalog {
                            custom_mounted.set(true);
                        }
                        add_mode.set(if has_catalog { "catalog".into() } else { "custom".into() });
                    }
                >{move || labels.get().add_provider}</button>
            </div>
            {move || add_open.get().then(|| {
                let catalog_available = !addable().is_empty();
                let locked = busy.get() || discovering.get();
                let mode = add_mode.get();
                view! {
                    <div class="models-add-card">
                        <div class="models-mode" role="tablist">
                            <button
                                role="tab"
                                class:active=move || add_mode.get() == "catalog"
                                disabled=locked || !catalog_available
                                title=move || if catalog_available { String::new() } else { labels.get().all_catalog_added.to_owned() }
                                on:click=move |_| {
                                    catalog_mounted.set(true);
                                    add_mode.set("catalog".into());
                                }
                            >{move || labels.get().catalog_provider}</button>
                            <button
                                role="tab"
                                class:active=move || add_mode.get() == "custom"
                                disabled=locked
                                on:click=move |_| {
                                    custom_mounted.set(true);
                                    add_mode.set("custom".into());
                                }
                            >{move || labels.get().custom_model_api}</button>
                        </div>
                        <p class="tool">
                            {if mode == "catalog" {
                                labels.get().catalog_purpose
                            } else {
                                labels.get().custom_purpose
                            }}
                        </p>
                        {catalog_mounted.get().then(|| view! {
                            <div class="models-add-panel" hidden=move || add_mode.get() != "catalog">
                                {(!catalog_available).then(|| view! {
                                    <p class="tool">{move || labels.get().all_catalog_added}</p>
                                })}
                                {catalog_available.then(|| view! {
                                    <div class="row">
                                        <select
                                            prop:value=move || add_choice.get()
                                            on:change=move |event| add_choice.set(event_target_value(&event))
                                        >
                                            <option value="">{move || labels.get().choose_catalog_provider}</option>
                                            {addable().into_iter().map(|entry| {
                                                let id = entry.id.clone();
                                                let label = format!("{} · {}", entry.display_name, entry.id);
                                                view! { <option value=id>{label}</option> }
                                            }).collect_view()}
                                        </select>
                                        <button
                                            on:click=move |_| add_catalog()
                                            disabled=move || busy.get() || add_choice.get().is_empty()
                                        >{move || labels.get().add}</button>
                                    </div>
                                })}
                            </div>
                        })}
                        {custom_mounted.get().then(|| view! {
                            <div class="models-add-panel" hidden=move || add_mode.get() != "custom">
                                <p class="tool">{move || labels.get().custom_purpose}</p>
                                <button on:click=move |_| add_custom() disabled=move || busy.get()>
                                    {move || labels.get().new_custom_provider}
                                </button>
                            </div>
                        })}
                        <div class="row">
                            <button on:click=move |_| {
                                add_open.set(false);
                                add_choice.set(String::new());
                            }>{move || labels.get().cancel}</button>
                        </div>
                    </div>
                }.into_any()
            })}
            {move || confirm.get().map(|action| {
                let (title, body) = match &action {
                    ConfirmAction::Provider { name, .. } => (
                        labels.get().delete_provider.to_owned(),
                        lang.get_untracked().models_delete_provider_confirm(name),
                    ),
                    ConfirmAction::Model { name, model_id, .. } => (
                        labels.get().delete_model.to_owned(),
                        lang.get_untracked().models_delete_model_confirm(model_id, name),
                    ),
                };
                let action_for_delete = action.clone();
                let aria_label = title.clone();
                view! {
                    <div class="models-modal" role="presentation">
                        <div class="models-modal-card" role="dialog" aria-modal="true" aria-label=aria_label>
                            <h4>{title}</h4>
                            <p>{body}</p>
                            <div class="row">
                                <button
                                    class="danger"
                                    disabled=move || busy.get()
                                    on:click=move |_| {
                                        match &action_for_delete {
                                            ConfirmAction::Provider { route, .. } => delete(route.clone()),
                                            ConfirmAction::Model { index, .. } => {
                                                editing.update(|draft| {
                                                    if let Some(draft) = draft
                                                        && *index < draft.models.len()
                                                    {
                                                        let _ = draft.models.remove(*index);
                                                    }
                                                });
                                            }
                                        }
                                        confirm.set(None);
                                    }
                                >{move || labels.get().delete}</button>
                                <button on:click=move |_| confirm.set(None)>{move || labels.get().cancel}</button>
                            </div>
                        </div>
                    </div>
                }
            })}
            <SlotRegion region="settings.models.footer" />
            <p class="tool models-status">{move || status.get()}</p>
        </div>
    }
}

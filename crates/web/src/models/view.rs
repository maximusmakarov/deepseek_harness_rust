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

            {move || {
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
                let header_tag = if declared { "custom".to_owned() } else { draft.id.clone() };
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
                                {move || {
                                    let Some(draft) = editing.get() else {
                                        return view! { <span></span> }.into_any();
                                    };
                                    let retry = draft
                                        .retry
                                        .clone()
                                        .unwrap_or_else(|| RetryDraft::new(RETRY_INHERITED_MODE));
                                    let effective = retry.effective();
                                    let mut codes = effective.codes.clone();
                                    for code in RETRY_CODE_CHOICES {
                                        if !codes.iter().any(|used| used == code) {
                                            codes.push(code.to_owned());
                                        }
                                    }
                                    let current_lang = lang.get_untracked();
                                    let validation = draft
                                        .retry
                                        .as_ref()
                                        .and_then(|retry| retry_validation(retry, current_lang).err());
                                    view! {
                                        <div class="models-field">
                                            <label>{move || labels.get().mode}</label>
                                            <select
                                                prop:value=retry.mode.clone()
                                                on:change=move |event| {
                                                    let selected = event_target_value(&event);
                                                    editing.update(|draft| {
                                                        if let Some(draft) = draft {
                                                            match draft.retry.as_mut() {
                                                                Some(retry) => {
                                                                    retry.mode = selected.clone();
                                                                    if selected == "always" {
                                                                        retry.max_retries = None;
                                                                        retry.codes = None;
                                                                    }
                                                                }
                                                                None => {
                                                                    if selected != RETRY_INHERITED_MODE {
                                                                        draft.retry = Some(RetryDraft::new(&selected));
                                                                    }
                                                                }
                                                            }
                                                        }
                                                    });
                                                }
                                            >
                                                <option value="normal">{move || labels.get().transient_only}</option>
                                                <option value="always">{move || labels.get().always_retry}</option>
                                            </select>
                                        </div>
                                        {(retry.mode == "normal").then(|| view! {
                                            <div class="models-field">
                                                <label>{move || labels.get().max_retries}</label>
                                                <input
                                                    placeholder=effective.max_retries.to_string()
                                                    prop:value=retry.max_retries.clone().unwrap_or_default()
                                                    on:input=move |event| {
                                                        let value = event_target_value(&event);
                                                        editing.update(|draft| {
                                                            if let Some(draft) = draft
                                                                && let Some(retry) = draft.retry.as_mut()
                                                            {
                                                                retry.max_retries = (!value.trim().is_empty()).then_some(value);
                                                            }
                                                        });
                                                    }
                                                />
                                            </div>
                                            <div class="models-codes">
                                                {codes.into_iter().map(|code| {
                                                    let code_value = code.clone();
                                                    let checked = effective.codes.iter().any(|selected| selected == &code);
                                                    let label = if RETRY_CODE_CHOICES.contains(&code.as_str()) {
                                                        retry_code_label(&code, &labels.get()).to_owned()
                                                    } else {
                                                        code.clone()
                                                    };
                                                    view! {
                                                        <label class="models-check">
                                                            <input
                                                                type="checkbox"
                                                                prop:checked=checked
                                                                on:change=move |event| {
                                                                    let checked = event_target_checked(&event);
                                                                    let code = code_value.clone();
                                                                    editing.update(|draft| {
                                                                        if let Some(draft) = draft
                                                                            && let Some(retry) = draft.retry.as_mut()
                                                                        {
                                                                            let mut codes = retry.effective_codes();
                                                                            if checked {
                                                                                if !codes.contains(&code) {
                                                                                    codes.push(code.clone());
                                                                                }
                                                                            } else {
                                                                                // The last ticked code cannot be cleared.
                                                                                if codes.len() <= 1 {
                                                                                    return;
                                                                                }
                                                                                codes.retain(|selected| selected != &code);
                                                                            }
                                                                            let inherited: Vec<String> = RETRY_DEFAULT_CODES.iter().map(|code| (*code).to_owned()).collect();
                                                                            retry.codes = (codes != inherited).then_some(codes);
                                                                        }
                                                                    });
                                                                }
                                                            />
                                                            {label}
                                                        </label>
                                                    }
                                                }).collect_view()}
                                                <div class="row">
                                                    <input
                                                        placeholder=move || labels.get().retry_custom_code
                                                        prop:value=move || retry_code_input.get()
                                                        on:input=move |event| retry_code_input.set(event_target_value(&event))
                                                        on:keydown=move |event| {
                                                            if event.key() == "Enter" {
                                                                event.prevent_default();
                                                                add_retry_code();
                                                            }
                                                        }
                                                    />
                                                    <button
                                                        type="button"
                                                        on:click=move |_| add_retry_code()
                                                    >{move || labels.get().add_code}</button>
                                                </div>
                                            </div>
                                        })}
                                        <details
                                            class="models-backoff"
                                            open=move || retry_backoff_open.get()
                                            on:toggle=move |event| {
                                                retry_backoff_open.set(event_target_open(&event));
                                            }
                                        >
                                            <summary>{move || labels.get().retry_backoff}</summary>
                                            <div class="models-field">
                                                <label>{move || labels.get().initial_delay_ms}</label>
                                                <input
                                                    placeholder=effective.initial_delay.to_string()
                                                    prop:value=retry.initial_delay.clone().unwrap_or_default()
                                                    on:input=move |event| {
                                                        let value = event_target_value(&event);
                                                        editing.update(|draft| {
                                                            if let Some(draft) = draft
                                                                && let Some(retry) = draft.retry.as_mut()
                                                            {
                                                                retry.initial_delay = (!value.trim().is_empty()).then_some(value);
                                                            }
                                                        });
                                                    }
                                                />
                                            </div>
                                            <div class="models-field">
                                                <label>{move || labels.get().max_delay_ms}</label>
                                                <input
                                                    placeholder=effective.max_delay.to_string()
                                                    prop:value=retry.max_delay.clone().unwrap_or_default()
                                                    on:input=move |event| {
                                                        let value = event_target_value(&event);
                                                        editing.update(|draft| {
                                                            if let Some(draft) = draft
                                                                && let Some(retry) = draft.retry.as_mut()
                                                            {
                                                                retry.max_delay = (!value.trim().is_empty()).then_some(value);
                                                            }
                                                        });
                                                    }
                                                />
                                            </div>
                                            <div class="models-field">
                                                <label>{move || labels.get().jitter_ratio}</label>
                                                <input
                                                    placeholder=effective.jitter.to_string()
                                                    prop:value=retry.jitter.clone().unwrap_or_default()
                                                    on:input=move |event| {
                                                        let value = event_target_value(&event);
                                                        editing.update(|draft| {
                                                            if let Some(draft) = draft
                                                                && let Some(retry) = draft.retry.as_mut()
                                                            {
                                                                retry.jitter = (!value.trim().is_empty()).then_some(value);
                                                            }
                                                        });
                                                    }
                                                />
                                            </div>
                                        </details>
                                        {validation.map(|message| view! {
                                            <p class="models-error" role="alert">{message}</p>
                                        })}
                                    }.into_any()
                                }}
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
            }}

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

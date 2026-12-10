//! Retry-policy editor of one provider card.
//!
//! The card stores retry fields as optional strings (empty inherits the
//! default), so every input writes straight into the `editing` draft and the
//! effective/validation view is recomputed from it.

use dshr_i18n::{Lang, ModelsLabels};

use super::*;

#[component]
pub(crate) fn RetryEditor(
    editing: RwSignal<Option<ProviderDraft>>,
    lang: RwSignal<Lang>,
    labels: Signal<ModelsLabels>,
    retry_code_input: RwSignal<String>,
    retry_backoff_open: RwSignal<bool>,
    add_retry_code: Callback<()>,
) -> impl IntoView {
    move || {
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
                                                                add_retry_code.run(());
                                                            }
                                                        }
                                                    />
                                                    <button
                                                        type="button"
                                                        on:click=move |_| add_retry_code.run(())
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
    }
}

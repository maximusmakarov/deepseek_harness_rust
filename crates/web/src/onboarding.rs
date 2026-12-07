//! First-run onboarding: the versioned welcome notice and the conditional
//! DeepSeek credential step.
//!
//! The React section registers these as product onboarding steps; dshr has no
//! plugin onboarding coordinator, so the shell owns the two built-in steps and
//! shows them above every surface. The Desktop shell suppresses both through
//! `DSHR_DESKTOP`, exactly like the Electron preload marker upstream.

use leptos::prelude::*;
use serde::Deserialize;
use wasm_bindgen_futures::spawn_local;

use dshr_i18n::Lang;

use crate::SlotRegion;
use crate::models::{WELCOME_VERSION, send, valid_api_key};

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
struct Health {
    #[serde(default)]
    desktop: bool,
    #[serde(default = "default_true")]
    credential_onboarding: bool,
}

fn default_true() -> bool {
    true
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
struct ProviderRow {
    #[serde(default)]
    usable: bool,
    #[serde(default)]
    credential_configured: Option<bool>,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
struct Snapshot {
    #[serde(default)]
    welcome_version: Option<u32>,
    #[serde(default)]
    credentials_revision: u64,
    #[serde(default)]
    providers: Vec<ProviderRow>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Step {
    Loading,
    Welcome,
    Credential,
    Done,
}

impl Step {
    fn next(self, health: &Health, snapshot: &Snapshot) -> Step {
        match self {
            Step::Loading => Step::Done,
            Step::Welcome => {
                if !needs_credential(health, snapshot) {
                    Step::Done
                } else {
                    Step::Credential
                }
            }
            Step::Credential => Step::Done,
            Step::Done => Step::Done,
        }
    }
}

/// Whether any provider can already serve requests; a usable one ends the
/// first-run credential step without rendering it.
fn any_usable(snapshot: &Snapshot) -> bool {
    snapshot
        .providers
        .iter()
        .any(|row| row.usable || row.credential_configured == Some(true))
}

fn needs_credential(health: &Health, snapshot: &Snapshot) -> bool {
    health.credential_onboarding && !any_usable(snapshot)
}

/// The step a freshly loaded page opens on.
fn initial_step(health: &Health, snapshot: &Snapshot) -> Step {
    if health.desktop {
        Step::Done
    } else if snapshot.welcome_version.unwrap_or(0) < WELCOME_VERSION {
        Step::Welcome
    } else if needs_credential(health, snapshot) {
        Step::Credential
    } else {
        Step::Done
    }
}

#[component]
pub fn Onboarding(token: RwSignal<String>, lang: RwSignal<Lang>) -> impl IntoView {
    let labels = Signal::derive(move || lang.get().models_labels());
    let step = RwSignal::new(Step::Loading);
    let health = RwSignal::new(Health::default());
    let snapshot = RwSignal::new(Snapshot::default());
    let error = RwSignal::new(String::new());
    let saving = RwSignal::new(false);
    let key = RwSignal::new(String::new());

    let load = move || {
        let value = token.get_untracked();
        if value.is_empty() {
            return;
        }
        spawn_local(async move {
            let health_reply = send("GET", "/v1/health", &value, None).await;
            let snapshot_reply = send("GET", "/v1/config/providers", &value, None).await;
            let (Ok(health_value), Ok(snapshot_value)) = (health_reply, snapshot_reply) else {
                // A failed join completes the pass without rendering: Models
                // remains the diagnostic surface, exactly like upstream.
                step.set(Step::Done);
                return;
            };
            let parsed_health: Health = serde_json::from_value(health_value).unwrap_or_default();
            let parsed_snapshot: Snapshot =
                serde_json::from_value(snapshot_value).unwrap_or_default();
            if parsed_health.desktop {
                step.set(Step::Done);
                return;
            }
            health.set(parsed_health.clone());
            snapshot.set(parsed_snapshot.clone());
            step.set(initial_step(&parsed_health, &parsed_snapshot));
        });
    };

    Effect::new(move |_| load());

    let acknowledge = move || {
        let value = token.get_untracked();
        saving.set(true);
        spawn_local(async move {
            match send(
                "POST",
                "/v1/config/providers/welcome",
                &value,
                Some(&serde_json::json!({"version": WELCOME_VERSION})),
            )
            .await
            {
                Ok(_) => {
                    error.set(String::new());
                    let next = step
                        .get_untracked()
                        .next(&health.get_untracked(), &snapshot.get_untracked());
                    step.set(next);
                }
                Err(message) => error.set(message),
            }
            saving.set(false);
        });
    };

    let save_key = move || {
        let value = token.get_untracked();
        let typed = key.get_untracked().trim().to_owned();
        if !valid_api_key(&typed) {
            error.set(labels.get().key_invalid_format.to_owned());
            return;
        }
        let expected = snapshot.get_untracked().credentials_revision;
        saving.set(true);
        spawn_local(async move {
            let body = serde_json::json!({
                "value": typed,
                "expected_revision": expected,
            });
            match send(
                "PUT",
                "/v1/credentials/DEEPSEEK_API_KEY",
                &value,
                Some(&body),
            )
            .await
            {
                Ok(_) => {
                    error.set(String::new());
                    step.set(Step::Done);
                }
                Err(message) => error.set(message),
            }
            saving.set(false);
        });
    };

    view! {
        {move || match step.get() {
            Step::Loading | Step::Done => view! { <span></span> }.into_any(),
            Step::Welcome => view! {
                <div class="models-modal onboarding-modal" role="presentation">
                    <div class="models-modal-card" role="dialog" aria-modal="true" aria-label=move || labels.get().welcome_title>
                        <h4>{move || labels.get().welcome_title}</h4>
                        <p>{move || labels.get().welcome_intro}</p>
                        {move || (!error.get().is_empty()).then(|| view! {
                            <p class="models-error" role="alert">{move || error.get()}</p>
                        })}
                        <div class="row">
                            <button
                                class="primary"
                                on:click=move |_| acknowledge()
                                disabled=move || saving.get()
                            >{move || labels.get().continue_label}</button>
                        </div>
                    </div>
                </div>
            }.into_any(),
            Step::Credential => view! {
                <div class="models-modal onboarding-modal" role="presentation">
                    <div class="models-modal-card" role="dialog" aria-modal="true" aria-label=move || labels.get().credential_title>
                        <h4>{move || labels.get().credential_title}</h4>
                        <p>{move || labels.get().credential_body}</p>
                        <SlotRegion region="settings.models.sign-in" />
                        <div class="models-field">
                            <label>{move || labels.get().deepseek_api_key}</label>
                            <input
                                type="password"
                                autocomplete="new-password"
                                placeholder="DEEPSEEK_API_KEY"
                                prop:value=move || key.get()
                                on:input=move |event| key.set(event_target_value(&event))
                            />
                            <span class="tool">{move || labels.get().stored_in_credentials}</span>
                        </div>
                        {move || (!error.get().is_empty()).then(|| view! {
                            <p class="models-error" role="alert">{move || error.get()}</p>
                        })}
                        <div class="row">
                            <button
                                class="primary"
                                on:click=move |_| save_key()
                                disabled=move || saving.get() || key.get().trim().is_empty()
                            >{move || labels.get().save_key}</button>
                            <button
                                on:click=move |_| step.set(Step::Done)
                                disabled=move || saving.get()
                            >{move || labels.get().configure_later}</button>
                        </div>
                    </div>
                </div>
            }.into_any(),
        }}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn health(desktop: bool, credential_onboarding: bool) -> Health {
        Health {
            desktop,
            credential_onboarding,
        }
    }

    fn snapshot(welcome: Option<u32>, usable: bool) -> Snapshot {
        Snapshot {
            welcome_version: welcome,
            credentials_revision: 0,
            providers: vec![ProviderRow {
                usable,
                credential_configured: None,
            }],
        }
    }

    #[test]
    fn first_run_steps_follow_desktop_and_usability() {
        assert_eq!(
            initial_step(&health(true, true), &snapshot(None, false)),
            Step::Done,
            "the desktop shell suppresses both steps"
        );
        assert_eq!(
            initial_step(&health(false, true), &snapshot(None, false)),
            Step::Welcome
        );
        assert_eq!(
            initial_step(
                &health(false, true),
                &snapshot(Some(WELCOME_VERSION), false)
            ),
            Step::Credential
        );
        assert_eq!(
            initial_step(&health(false, true), &snapshot(Some(WELCOME_VERSION), true)),
            Step::Done,
            "a usable provider ends the credential step"
        );
        assert_eq!(
            initial_step(
                &health(false, false),
                &snapshot(Some(WELCOME_VERSION), false)
            ),
            Step::Done,
            "credential_onboarding=false disables only the key step"
        );
        assert_eq!(
            Step::Welcome.next(
                &health(false, true),
                &snapshot(Some(WELCOME_VERSION), false)
            ),
            Step::Credential
        );
        assert_eq!(
            Step::Welcome.next(&health(false, true), &snapshot(Some(WELCOME_VERSION), true)),
            Step::Done
        );
    }
}

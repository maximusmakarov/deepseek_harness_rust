//! Settings dialog of the shell: connection, account, models hints and plugin
//! preferences. Extracted from the App view; state and actions arrive as props.

use leptos::prelude::*;

use crate::models::ModelsSettings;
use crate::shell::invoke_desktop;
use crate::ui::api::*;
use crate::ui::icons::Icon;
use crate::ui::modes::{PRESET_OPTIONS, access_label, or_dash, preset_icon};
use crate::ui::plugin_settings::PluginSettings;
use crate::ui::slots::SlotRegion;

use serde_json::Value;

#[component]
pub(crate) fn SettingsDialog(
    account: RwSignal<AccountInfo>,
    default_preset: RwSignal<String>,
    desktop_update: RwSignal<DesktopUpdateResponse>,
    enter_to_send: RwSignal<bool>,
    installed_plugins: RwSignal<Vec<InstalledPlugin>>,
    lang: RwSignal<dshr_i18n::Lang>,
    plugins_open: RwSignal<bool>,
    server_access: RwSignal<String>,
    settings_brave: RwSignal<String>,
    settings_language: RwSignal<String>,
    settings_open: RwSignal<bool>,
    settings_search: RwSignal<String>,
    settings_server: RwSignal<String>,
    settings_tab: RwSignal<String>,
    settings_ui_status: RwSignal<String>,
    status: RwSignal<String>,
    theme: RwSignal<String>,
    token: RwSignal<String>,
    apply_theme: Callback<String>,
    broadcast_host_state: Callback<()>,
    load_account: Callback<()>,
    load_desktop_update: Callback<()>,
    load_search: Callback<()>,
    load_server: Callback<()>,
    load_ui_config: Callback<()>,
    plugin_action: Callback<(&'static str, Value)>,
    save_credential_onboarding: Callback<bool>,
    save_default_preset: Callback<String>,
    save_enter_to_send: Callback<bool>,
    save_language: Callback<String>,
    save_search: Callback<()>,
) -> impl IntoView {
    let apply_theme = move |value: String| apply_theme.run(value);
    let broadcast_host_state = move || broadcast_host_state.run(());
    let load_account = move || load_account.run(());
    let load_desktop_update = move || load_desktop_update.run(());
    let load_search = move || load_search.run(());
    let load_server = move || load_server.run(());
    let load_ui_config = move || load_ui_config.run(());
    let plugin_action = move |path: &'static str, body: Value| plugin_action.run((path, body));
    let save_credential_onboarding = move |enabled: bool| save_credential_onboarding.run(enabled);
    let save_default_preset = move |value: String| save_default_preset.run(value);
    let save_enter_to_send = move |enabled: bool| save_enter_to_send.run(enabled);
    let save_language = move |language: String| save_language.run(language);
    let save_search = move || save_search.run(());

    move || {
        settings_open.get().then(|| view! {
            <div class="modal-mask" on:click=move |_| settings_open.set(false)></div>
            <dialog open class="settings-dialog" aria-modal="true">
                <SlotRegion region="settings.icon" />
                <h3>"Settings"</h3>
                <button
                    class="settings-close"
                    title="Close settings"
                    on:click=move |_| settings_open.set(false)
                ><Icon name="x" /><span>"Close"</span></button>
                <div class="settings">
                    <nav class="settings-nav">
                        <button
                            class:active=move || settings_tab.get() == "account"
                            on:click=move |_| { settings_tab.set("account".into()); load_account(); }
                        ><Icon name="user" /><span>"Account"</span></button>
                        <button
                            class:active=move || settings_tab.get() == "general"
                            on:click=move |_| {
                                settings_tab.set("general".into());
                                load_ui_config();
                                load_desktop_update();
                            }
                        ><Icon name="sun" /><span>"General"</span></button>
                        <button
                            class:active=move || settings_tab.get() == "presets"
                            on:click=move |_| { settings_tab.set("presets".into()); load_ui_config(); }
                        ><Icon name="network" /><span>"Agent presets"</span></button>
                        <button
                            class:active=move || settings_tab.get() == "connection"
                            on:click=move |_| { settings_tab.set("connection".into()); load_server(); }
                        ><Icon name="link" /><span>"Connection"</span></button>
                        <button
                            class:active=move || settings_tab.get() == "models"
                            on:click=move |_| settings_tab.set("models".into())
                        ><Icon name="data" /><span>"Models"</span></button>
                        <button
                            class:active=move || settings_tab.get() == "search"
                            on:click=move |_| { settings_tab.set("search".into()); load_search(); }
                        ><Icon name="search" /><span>"Web search"</span></button>
                        <button
                            class:active=move || settings_tab.get() == "plugins"
                            on:click=move |_| settings_tab.set("plugins".into())
                        ><Icon name="plugins" /><span>"Built-in plugins"</span></button>

                    </nav>
                    <div class="settings-body">
                        {move || (settings_tab.get() == "account").then(|| view! {
                            <div class="settings-section">
                                <h4>"Account"</h4>
                                <p class="tool">
                                    "dshr has no cloud account: this home is the local identity the server runs with. Provider credentials and sign-in live in Models or in the desktop Settings window."
                                </p>
                                <dl class="account-grid">
                                    <div>
                                        <dt>"Version"</dt>
                                        <dd>{move || or_dash(&account.get().version)}</dd>
                                    </div>
                                    <div>
                                        <dt>"Profile"</dt>
                                        <dd>{move || or_dash(&account.get().profile)}</dd>
                                    </div>
                                    <div>
                                        <dt>"Home"</dt>
                                        <dd><code>{move || or_dash(&account.get().home)}</code></dd>
                                    </div>
                                    <div>
                                        <dt>"Workspace"</dt>
                                        <dd><code>{move || or_dash(&account.get().workspace)}</code></dd>
                                    </div>
                                    <div>
                                        <dt>"Permission"</dt>
                                        <dd>{move || access_label(&server_access.get())}</dd>
                                    </div>
                                    <div>
                                        <dt>"License"</dt>
                                        <dd>{move || or_dash(&account.get().license)}</dd>
                                    </div>
                                    <div>
                                        <dt>"Desktop shell"</dt>
                                        <dd>{move || if account.get().desktop { "yes" } else { "no" }}</dd>
                                    </div>
                                </dl>
                                <p class="tool">
                                    "File inspection and tool approvals stay inside the workspace above."
                                </p>
                                <div class="row">
                                    <button on:click=move |_| load_account()>"Refresh"</button>
                                    <button on:click=move |_| settings_tab.set("models".into())>"Open Models"</button>
                                    <button on:click=move |_| { settings_tab.set("connection".into()); load_server(); }>"Open Connection"</button>
                                </div>
                            </div>
                        })}
                        {move || (settings_tab.get() == "connection").then(|| view! {
                            <div>
                                <p class="tool">"Loopback sessions authenticate automatically. For a remote server, open its URL with ?token=… or use the desktop attach settings."</p>
                                <p class="tool" style="white-space: pre-wrap">{move || settings_server.get()}</p>
                                <p class="tool">"API key, провайдер и сервер задаются на одном экране Settings десктопа (Sign in with DeepSeek, desktop.env / desktop-server.json). Веб-UI показывает состояние подключения."</p>
                                <div class="settings-field">
                                    <span class="settings-field-label">"Project folder"</span>
                                    <code>{move || or_dash(&account.get().workspace)}</code>
                                    <p class="tool">"New sessions run in this folder; old sessions keep the folder where they were created. Change it from the tray → Settings… → Project folder, or with the button below in the desktop app."</p>
                                    <div class="row">
                                        {move || account.get().desktop.then(|| view! {
                                            <button on:click=move |_| {
                                                if !invoke_desktop("choose_project_folder") {
                                                    status.set("Use the tray → Settings… → Project folder to change it.".into());
                                                }
                                            }>"Choose folder…"</button>
                                        })}
                                        <button on:click=move |_| load_account()>"Refresh"</button>
                                    </div>
                                </div>
                                <div class="row">
                                    <button on:click=move |_| load_server()>"Refresh connection"</button>
                                </div>
                            </div>
                        })}
                        {move || (settings_tab.get() == "general").then(|| view! {
                            <div class="settings-section">
                                <h4>"General"</h4>
                                <p class="tool">
                                    "Appearance and language apply immediately in this browser; ui.language is stored in config.yaml so every client of this home sees it."
                                </p>
                                <div class="settings-field">
                                    <span class="settings-field-label">"Theme"</span>
                                    <div class="row">
                                        <button
                                            class:active=move || theme.get() == "dark"
                                            on:click=move |_| {
                                                theme.set("dark".into());
                                                apply_theme("dark".into());
                                                broadcast_host_state();
                                            }
                                        >"Dark"</button>
                                        <button
                                            class:active=move || theme.get() == "light"
                                            on:click=move |_| {
                                                theme.set("light".into());
                                                apply_theme("light".into());
                                                broadcast_host_state();
                                            }
                                        >"Light"</button>
                                    </div>
                                </div>
                                <div class="settings-field">
                                    <label class="settings-field-label" for="settings-language">"Language"</label>
                                    <select
                                        id="settings-language"
                                        prop:value=move || {
                                            let value = settings_language.get();
                                            if value.is_empty() {
                                                lang.get().code().to_owned()
                                            } else {
                                                value
                                            }
                                        }
                                        on:change=move |event| save_language(event_target_value(&event))
                                    >
                                        <option value="en">"English"</option>
                                        <option value="ru">"Русский"</option>
                                    </select>
                                    <span class="tool">{move || settings_ui_status.get()}</span>
                                </div>
                                <div class="settings-field">
                                    <span class="settings-field-label">"Credential onboarding"</span>
                                    <button
                                        type="button"
                                        class="switch"
                                        class:on=move || account.get().credential_onboarding
                                        role="switch"
                                        aria-checked=move || account.get().credential_onboarding.to_string()
                                        title="Offer the first-run DeepSeek key step"
                                        on:click=move |_| save_credential_onboarding(!account.get_untracked().credential_onboarding)
                                    ><span class="switch-knob"></span></button>
                                    <span class="tool">"Applies to the next page load."</span>
                                </div>
                                {move || {
                                    let update = desktop_update.get();
                                    if !update.available {
                                        return None;
                                    }
                                    let status = update.status.clone().unwrap_or_default();
                                    let phase = status["phase"].as_str().unwrap_or("unknown");
                                    let version = status["version"].as_str().unwrap_or_default();
                                    let error = status["errorKind"].as_str().unwrap_or_default();
                                    let detail = status["detail"].as_str().unwrap_or_default();
                                    let mut line = format!("{} · {phase}", update.channel);
                                    if !version.is_empty() {
                                        line.push_str(&format!(" · {version}"));
                                    }
                                    if !error.is_empty() {
                                        line.push_str(&format!(" · {error}"));
                                    }
                                    if !detail.is_empty() {
                                        line.push_str(&format!(" — {detail}"));
                                    }
                                    Some(view! {
                                        <div class="settings-field" data-desktop-update>
                                            <span class="settings-field-label">"Desktop update"</span>
                                            <span class="tool">{line}</span>
                                        </div>
                                    })
                                }}
                                <div class="settings-field">
                                    <span class="settings-field-label">"Enter"</span>
                                    <button
                                        type="button"
                                        class="switch"
                                        class:on=move || enter_to_send.get()
                                        role="switch"
                                        aria-checked=move || enter_to_send.get().to_string()
                                        data-setting="enter-to-send"
                                        title="Enter sends the message"
                                        on:click=move |_| save_enter_to_send(!enter_to_send.get_untracked())
                                    ><span class="switch-knob"></span></button>
                                    <span class="tool">
                                        "On: Enter sends, Shift+Enter is a newline. Off: Enter is a newline, Ctrl/Cmd+Enter sends."
                                    </span>
                                </div>
                            </div>
                        })}
                        {move || (settings_tab.get() == "presets").then(|| view! {
                            <div class="settings-section">
                                <h4>"Agent presets"</h4>
                                <p class="tool">
                                    "The composer runs a turn under one role. Plan, Question and Orchestration are read-only; Coding uses the access level selected next to the mode chip."
                                </p>
                                <div class="preset-grid">
                                    {PRESET_OPTIONS.into_iter().map(|option| {
                                        let key = option.key;
                                        let is_default = move || default_preset.get() == key;
                                        let mode = match key {
                                            "coding" => "Uses the access level",
                                            _ => "Read only",
                                        };
                                        view! {
                                            <article class="preset-card" class:active=is_default data-preset=key>
                                                <div class="preset-card-head">
                                                    <span class="preset-card-icon"><Icon name=preset_icon(key) /></span>
                                                    <div class="preset-card-title">
                                                        <strong>{option.label}</strong>
                                                        <span class="preset-card-role">{option.role}</span>
                                                    </div>
                                                    {move || is_default().then(|| view! {
                                                        <span class="preset-card-badge">"Default"</span>
                                                    })}
                                                </div>
                                                <p class="preset-card-desc">{option.description}</p>
                                                <div class="preset-card-foot">
                                                    <span class="preset-card-mode">{mode}</span>
                                                    <button
                                                        type="button"
                                                        class="preset-default-button"
                                                        disabled=is_default
                                                        on:click=move |_| save_default_preset(key.to_owned())
                                                    >{move || if is_default() { "Default for new sessions" } else { "Make default" }}</button>
                                                </div>
                                            </article>
                                        }
                                    }).collect_view()}
                                </div>
                                <p class="tool">
                                    "The default applies to new sessions; an open session keeps the mode persisted for it. Change one turn's mode from the chip in the composer."
                                </p>
                            </div>
                        })}
                        {move || (settings_tab.get() == "models").then(|| view! {
                            <ModelsSettings token=token lang=lang />
                        })}
                        {move || (settings_tab.get() == "search").then(|| view! {
                            <div class="settings-section">
                                <h4>"Web search"</h4>
                                <div class="row">
                                    <label>"Brave Search API key"</label>
                                    <input
                                        placeholder="leave empty to keep the saved key"
                                        prop:value=move || settings_brave.get()
                                        on:input=move |event| settings_brave.set(event_target_value(&event))
                                    />
                                </div>
                                <p class="tool">{move || settings_search.get()}</p>
                                <div class="row">
                                    <button on:click=move |_| save_search()>"Save key"</button>
                                    <button on:click=move |_| load_search()>"Refresh"</button>
                                </div>
                            </div>
                        })}

                        {move || (settings_tab.get() == "plugins").then(|| view! {
                            <div class="settings-section">
                                <h4>"Built-in plugins"</h4>
                                <p class="tool">"Inspect the plugins this deployment ships. Configure or install more on the Plugins page."</p>
                                <div class="settings-plugin-list">
                                    <For
                                        each=move || installed_plugins.get()
                                        key=|plugin| plugin.name.clone()
                                        children=move |plugin| {
                                            let name = plugin.name.clone();
                                            let toggle_name = plugin.name.clone();
                                            let enabled = plugin.enabled;
                                            view! {
                                                <div class="settings-plugin-row">
                                                    <Icon name="plugins" />
                                                    <div class="settings-plugin-copy">
                                                        <strong>{name}</strong>
                                                        <span>{if enabled { "Enabled" } else { "Disabled" }}</span>
                                                    </div>
                                                    <button
                                                        class="switch"
                                                        class:on=enabled
                                                        role="switch"
                                                        aria-checked=enabled.to_string()
                                                        title=if enabled { "Disable plugin" } else { "Enable plugin" }
                                                        on:click=move |_| plugin_action(
                                                            "/v1/plugins/toggle",
                                                            serde_json::json!({"name": toggle_name.clone(), "enabled": !enabled}),
                                                        )
                                                    ><span class="switch-knob"></span></button>
                                                </div>
                                            }
                                        }
                                    />
                                </div>
                                <div class="row">
                                    <button on:click=move |_| { settings_open.set(false); plugins_open.set(true); }>"Open Plugins"</button>
                                </div>
                                <h4>"Plugin settings"</h4>
                                <p class="tool">"Generated pages for the settings namespaces plugins expose. A plugin that ships its own page opts out automatically."</p>
                                <PluginSettings token=token />
                            </div>
                        })}
                        <SlotRegion
                            region="settings.section"
                            owner_props="{\"close\":{\"$callback\":\"settings.section.close\"}}".to_string()
                        />
                        <SlotRegion region="settings.action" />
                    </div>
                </div>
            </dialog>
        })
    }
}

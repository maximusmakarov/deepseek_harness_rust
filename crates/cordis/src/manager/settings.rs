//! Skills and settings control tools of running plugin host halves.
//!
//! Both are asked over the sidecar control tools (`__dshr_skills`,
//! `__dshr_settings`); a plugin that fails to answer contributes nothing, so one
//! broken plugin cannot blank the skills list or the Settings page.

use super::{CordisManager, PluginSettings, PluginSkill, SettingsError, lock};

impl CordisManager {
    /// C6.1: skill candidates from every running plugin host half.
    ///
    /// Each sidecar is asked through its `__dshr_skills` control tool; provider
    /// ids are namespaced by the plugin name because a plugin may register
    /// several providers. A sidecar that fails to answer contributes nothing —
    /// one broken plugin must not hide the others' skills.
    pub async fn skill_candidates(&self) -> Vec<PluginSkill> {
        let live: Vec<(String, dshr_mcp::McpBackend)> = {
            let running = lock(&self.running);
            running
                .iter()
                .map(|(name, live)| (name.clone(), live.backend.clone()))
                .collect()
        };
        let mut skills = Vec::new();
        for (plugin, backend) in live {
            let request = serde_json::json!({"action": "list"});
            let Ok(result) = backend.call_tool("__dshr_skills", request).await else {
                continue;
            };
            if result.is_error {
                continue;
            }
            let Ok(value) = serde_json::from_str::<serde_json::Value>(&result.content) else {
                continue;
            };
            let Some(list) = value.get("skills").and_then(|skills| skills.as_array()) else {
                continue;
            };
            for entry in list {
                let Some(index) = entry.get("index").and_then(|index| index.as_u64()) else {
                    continue;
                };
                let Some(name) = entry.get("name").and_then(|name| name.as_str()) else {
                    continue;
                };
                skills.push(PluginSkill {
                    provider: format!("{plugin}#{index}"),
                    name: name.to_owned(),
                    description: entry
                        .get("description")
                        .and_then(|description| description.as_str())
                        .unwrap_or_default()
                        .to_owned(),
                    candidate: entry
                        .get("candidate")
                        .cloned()
                        .unwrap_or(serde_json::Value::Null),
                });
            }
        }
        skills.sort_by(|left, right| {
            left.name
                .cmp(&right.name)
                .then(left.provider.cmp(&right.provider))
        });
        skills
    }

    /// Body of one advertised candidate, loaded from the plugin that owns it.
    ///
    /// `provider` is a value returned by [`Self::skill_candidates`]; a plugin
    /// that has since stopped or a provider that no longer serves the candidate
    /// yields `None`.
    pub async fn skill_body(
        &self,
        provider: &str,
        candidate: &serde_json::Value,
    ) -> Option<String> {
        let (plugin, index) = provider.split_once('#')?;
        let index: u64 = index.parse().ok()?;
        let backend = { lock(&self.running).get(plugin)?.backend.clone() };
        let request = serde_json::json!({
            "action": "get",
            "index": index,
            "candidate": candidate,
        });
        let result = backend.call_tool("__dshr_skills", request).await.ok()?;
        if result.is_error {
            return None;
        }
        let value: serde_json::Value = serde_json::from_str(&result.content).ok()?;
        if let Some(error) = value.get("error").and_then(|error| error.as_str()) {
            eprintln!("dshr: plugin skill '{provider}' failed: {error}");
            return None;
        }
        value
            .get("body")
            .and_then(|body| body.as_str())
            .map(str::to_owned)
    }

    /// Settings namespaces of every running plugin, with the plugin name
    /// attached (C5.6c).
    ///
    /// Each sidecar answers its `__dshr_settings` control tool; a plugin that
    /// fails to answer contributes nothing, so one broken plugin cannot blank
    /// the settings page. Namespaces are sorted by plugin and then by name.
    pub async fn settings_namespaces(&self) -> Vec<PluginSettings> {
        let live: Vec<(String, dshr_mcp::McpBackend)> = {
            let running = lock(&self.running);
            running
                .iter()
                .map(|(name, live)| (name.clone(), live.backend.clone()))
                .collect()
        };
        let mut namespaces = Vec::new();
        for (plugin, backend) in live {
            let request = serde_json::json!({"action": "list"});
            let Ok(result) = backend.call_tool("__dshr_settings", request).await else {
                continue;
            };
            if result.is_error {
                continue;
            }
            let Ok(value) = serde_json::from_str::<serde_json::Value>(&result.content) else {
                continue;
            };
            let Some(list) = value.get("namespaces").and_then(|list| list.as_array()) else {
                continue;
            };
            for namespace in list {
                namespaces.push(PluginSettings {
                    plugin: plugin.clone(),
                    namespace: namespace.clone(),
                });
            }
        }
        namespaces.sort_by(|left, right| {
            left.plugin.cmp(&right.plugin).then_with(|| {
                let left_ns = left
                    .namespace
                    .get("ns")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or_default();
                let right_ns = right
                    .namespace
                    .get("ns")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or_default();
                left_ns.cmp(right_ns)
            })
        });
        namespaces
    }

    /// Applies one user-layer patch to a plugin settings namespace.
    ///
    /// `expected` is the revision the page rendered; a mismatch is returned as
    /// [`SettingsError::Revision`] rather than overwriting a newer value.
    pub async fn update_settings(
        &self,
        plugin: &str,
        ns: &str,
        patch: serde_json::Value,
        expected: Option<u64>,
    ) -> Result<serde_json::Value, SettingsError> {
        let backend = {
            let running = lock(&self.running);
            running.get(plugin).map(|live| live.backend.clone())
        }
        .ok_or_else(|| SettingsError::UnknownPlugin(plugin.to_owned()))?;
        let request = serde_json::json!({
            "action": "update",
            "ns": ns,
            "patch": patch,
            "expectedRevision": expected,
        });
        let result = backend
            .call_tool("__dshr_settings", request)
            .await
            .map_err(|error| SettingsError::Transport(error.to_string()))?;
        if result.is_error {
            return Err(SettingsError::Rejected(result.content));
        }
        let value: serde_json::Value = serde_json::from_str(&result.content)
            .map_err(|error| SettingsError::Transport(error.to_string()))?;
        if let Some(error) = value.get("error").and_then(serde_json::Value::as_str) {
            return Err(
                match value.get("code").and_then(serde_json::Value::as_str) {
                    Some("revision") => SettingsError::Revision(
                        value
                            .get("revision")
                            .and_then(serde_json::Value::as_u64)
                            .unwrap_or(0),
                    ),
                    Some("missing") => SettingsError::UnknownNamespace(ns.to_owned()),
                    _ => SettingsError::Rejected(error.to_owned()),
                },
            );
        }
        value
            .get("namespace")
            .cloned()
            .ok_or_else(|| SettingsError::Transport("empty settings reply".into()))
    }
}

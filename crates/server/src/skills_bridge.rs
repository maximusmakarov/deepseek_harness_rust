//! Plugin-provided skills: `dshr-skills` ↔ Cordis sidecars (ADR-050).
//!
//! The sidecar keeps the provider factories a plugin registers; the manager
//! asks every running sidecar for candidates and loads a body only when the
//! model actually asks for that skill. Candidates are pushed into the registry
//! so `catalog()`/`listing()` stay synchronous.

use std::sync::Arc;

use dshr_cordis::CordisManager;
use dshr_skills::{ExternalSkill, ExternalSkills, SkillRegistry};

/// Loads the body of a plugin-advertised skill through the plugin supervisor.
///
/// The source is attached to the registry before the supervisor exists — the
/// skill tool has to be registered before the serving tool table is filtered —
/// so the manager arrives later through [`SidecarSkills::attach`].
pub struct SidecarSkills {
    manager: Arc<std::sync::RwLock<Option<Arc<CordisManager>>>>,
}

impl SidecarSkills {
    #[must_use]
    pub fn new() -> Self {
        Self {
            manager: Arc::new(std::sync::RwLock::new(None)),
        }
    }

    /// Binds the supervisor this source will query.
    pub fn attach(&self, manager: Arc<CordisManager>) {
        let mut slot = self
            .manager
            .write()
            .unwrap_or_else(|error| error.into_inner());
        *slot = Some(manager);
    }

    fn manager(&self) -> Option<Arc<CordisManager>> {
        self.manager
            .read()
            .unwrap_or_else(|error| error.into_inner())
            .clone()
    }
}

impl Default for SidecarSkills {
    fn default() -> Self {
        Self::new()
    }
}

#[async_trait::async_trait]
impl ExternalSkills for SidecarSkills {
    async fn body(&self, skill: &ExternalSkill) -> Option<String> {
        let manager = self.manager()?;
        manager.skill_body(&skill.provider, &skill.candidate).await
    }
}

/// Replaces the registry's plugin candidates with what the sidecars advertise
/// right now. Called after `manager.sync(...)` and on every plugin event.
pub async fn refresh_plugin_skills(manager: &CordisManager, registry: &SkillRegistry) {
    let skills = manager
        .skill_candidates()
        .await
        .into_iter()
        .map(|skill| ExternalSkill {
            provider: skill.provider,
            name: skill.name,
            description: skill.description,
            candidate: skill.candidate,
        })
        .collect();
    registry.set_external(skills);
}

#[cfg(test)]
mod tests {
    use super::*;
    use dshr_cordis::manager::ToolFilter;
    use dshr_tools::ToolRegistry;
    use serde_json::json;

    fn manager() -> Arc<CordisManager> {
        CordisManager::new(
            Arc::new(ToolRegistry::new()),
            std::path::PathBuf::from("."),
            std::path::PathBuf::from("."),
            ToolFilter::default(),
        )
    }

    #[tokio::test]
    async fn no_sidecars_means_no_candidates() {
        let manager = manager();
        assert!(manager.skill_candidates().await.is_empty());
        assert!(manager.skill_body("demo#0", &json!({})).await.is_none());
    }

    #[tokio::test]
    async fn unattached_source_loads_nothing() {
        let source = SidecarSkills::new();
        let skill = ExternalSkill {
            provider: "demo#0".to_owned(),
            name: "demo".to_owned(),
            description: String::new(),
            candidate: json!({}),
        };
        assert!(source.body(&skill).await.is_none());
    }

    #[tokio::test]
    async fn refresh_clears_candidates_when_plugins_are_gone() {
        let manager = manager();
        let registry = SkillRegistry::default();
        registry.set_external(vec![ExternalSkill {
            provider: "gone#0".to_owned(),
            name: "stale".to_owned(),
            description: "from a plugin that stopped".to_owned(),
            candidate: json!({}),
        }]);
        assert_eq!(registry.external_count(), 1);

        refresh_plugin_skills(&manager, &registry).await;
        assert_eq!(registry.external_count(), 0);
        assert!(registry.catalog().is_empty());
    }
}

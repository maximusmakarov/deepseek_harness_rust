#![forbid(unsafe_code)]
//! Skill discovery and lazy loading.
//!
//! A skill is a directory with `SKILL.md`. Optional front matter carries
//! `name` and `description`; the body is loaded only when the model calls the
//! `skill` tool.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{Arc, RwLock};

use async_trait::async_trait;
use dshr_tools::{Tool, ToolCtx, ToolError, ToolOutcome};
use serde_json::{Value, json};

#[derive(Debug, Clone)]
pub struct Skill {
    pub name: String,
    pub description: String,
    pub body: String,
    pub path: PathBuf,
}

/// A skill advertised by a plugin provider rather than by a `SKILL.md` on disk.
///
/// `provider` names the registration the candidate came from
/// (`<plugin>#<index>`); `candidate` is the provider's own object, passed back
/// untouched when the body is loaded (the plugin decides what it means).
#[derive(Debug, Clone, PartialEq)]
pub struct ExternalSkill {
    pub provider: String,
    pub name: String,
    pub description: String,
    pub candidate: Value,
}

/// Plugin-provided skills: candidates are pushed by the host, bodies are loaded
/// lazily because fetching one may call a network provider.
#[async_trait]
pub trait ExternalSkills: Send + Sync {
    /// Markdown body for one advertised candidate, or `None` when the provider
    /// no longer offers it.
    async fn body(&self, skill: &ExternalSkill) -> Option<String>;
}

/// Filesystem skills plus the candidates plugins advertise through [`ExternalSkills`].
#[derive(Clone, Default)]
pub struct SkillRegistry {
    skills: BTreeMap<String, Skill>,
    external: Arc<RwLock<BTreeMap<String, ExternalSkill>>>,
    source: Arc<RwLock<Option<Arc<dyn ExternalSkills>>>>,
}

impl std::fmt::Debug for SkillRegistry {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("SkillRegistry")
            .field("skills", &self.skills.len())
            .field("external", &self.external_count())
            .finish()
    }
}

impl SkillRegistry {
    /// Discovers `<dir>/<name>/SKILL.md` under each directory, first match wins.
    #[must_use]
    pub fn discover(dirs: &[PathBuf]) -> Self {
        let mut skills = BTreeMap::new();
        for base in dirs {
            let Ok(entries) = std::fs::read_dir(base) else {
                continue;
            };
            for entry in entries.flatten() {
                let path = entry.path();
                if !path.is_dir() {
                    continue;
                }
                let file = path.join("SKILL.md");
                let Ok(text) = std::fs::read_to_string(&file) else {
                    continue;
                };
                let fallback = path
                    .file_name()
                    .and_then(|name| name.to_str())
                    .unwrap_or("skill")
                    .to_owned();
                let (name, description, body) = parse_skill(&text, &fallback);
                skills.entry(name.clone()).or_insert(Skill {
                    name,
                    description,
                    body,
                    path: file,
                });
            }
        }
        Self {
            skills,
            external: Arc::new(RwLock::new(BTreeMap::new())),
            source: Arc::new(RwLock::new(None)),
        }
    }

    /// File skills first, then plugin-advertised ones that do not shadow a file.
    #[must_use]
    pub fn catalog(&self) -> Vec<(String, String)> {
        let mut catalog: Vec<(String, String)> = self
            .skills
            .values()
            .map(|skill| (skill.name.clone(), skill.description.clone()))
            .collect();
        for (name, skill) in self.external_map().iter() {
            if !self.skills.contains_key(name) {
                catalog.push((skill.name.clone(), skill.description.clone()));
            }
        }
        catalog
    }

    /// Model-facing listing for `skill` without a name: where each skill comes
    /// from decides how it is loaded.
    #[must_use]
    pub fn listing(&self) -> String {
        let mut lines = vec!["# Skills".to_owned()];
        for skill in self.skills.values() {
            lines.push(format!("- `{}` — {} (file)", skill.name, skill.description));
        }
        for skill in self.external_map().values() {
            if self.skills.contains_key(&skill.name) {
                continue;
            }
            lines.push(format!(
                "- `{}` — {} (plugin {})",
                skill.name, skill.description, skill.provider
            ));
        }
        if lines.len() == 1 {
            lines.push("- none".to_owned());
        }
        lines.join("\n")
    }

    /// Replaces the plugin-advertised candidates in one swap.
    pub fn set_external(&self, skills: Vec<ExternalSkill>) {
        let mut map = BTreeMap::new();
        for skill in skills {
            map.entry(skill.name.clone()).or_insert(skill);
        }
        let mut external = self
            .external
            .write()
            .unwrap_or_else(|error| error.into_inner());
        *external = map;
    }

    /// Registers the body loader plugin candidates are resolved against.
    pub fn attach_source(&self, source: Arc<dyn ExternalSkills>) {
        let mut slot = self
            .source
            .write()
            .unwrap_or_else(|error| error.into_inner());
        *slot = Some(source);
    }

    #[must_use]
    pub fn has_source(&self) -> bool {
        self.source
            .read()
            .unwrap_or_else(|error| error.into_inner())
            .is_some()
    }

    #[must_use]
    pub fn external(&self, name: &str) -> Option<ExternalSkill> {
        self.external_map().get(name).cloned()
    }

    #[must_use]
    pub fn external_count(&self) -> usize {
        self.external_map().len()
    }

    fn external_map(&self) -> std::sync::RwLockReadGuard<'_, BTreeMap<String, ExternalSkill>> {
        self.external
            .read()
            .unwrap_or_else(|error| error.into_inner())
    }

    fn source_slot(&self) -> Option<Arc<dyn ExternalSkills>> {
        self.source
            .read()
            .unwrap_or_else(|error| error.into_inner())
            .clone()
    }

    #[must_use]
    pub fn names(&self) -> Vec<String> {
        self.skills.keys().cloned().collect()
    }

    #[must_use]
    pub fn get(&self, name: &str) -> Option<&Skill> {
        self.skills.get(name)
    }

    /// True when nothing can be loaded: no file skills, no plugin candidates and
    /// no source that could deliver them later.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.skills.is_empty() && self.external_count() == 0 && !self.has_source()
    }

    #[must_use]
    pub fn tool(self: &Arc<Self>) -> SkillTool {
        SkillTool {
            registry: Arc::clone(self),
        }
    }
}

fn parse_skill(text: &str, fallback: &str) -> (String, String, String) {
    let mut name = fallback.to_owned();
    let mut description = String::new();
    let mut body = text.trim().to_owned();

    if let Some(rest) = text.strip_prefix("---\n")
        && let Some(end) = rest.find("\n---")
    {
        let front = &rest[..end];
        body = rest[end + 4..].trim().to_owned();
        for line in front.lines() {
            let Some((key, value)) = line.split_once(':') else {
                continue;
            };
            let value = value.trim().trim_matches('"').trim_matches('\'');
            match key.trim() {
                "name" if !value.is_empty() => name = value.to_owned(),
                "description" if !value.is_empty() => description = value.to_owned(),
                _ => {}
            }
        }
    }

    if description.is_empty() {
        description = body
            .lines()
            .find(|line| !line.trim().is_empty() && !line.starts_with('#'))
            .unwrap_or("")
            .trim()
            .chars()
            .take(160)
            .collect();
    }

    (name, description, body)
}

pub struct SkillTool {
    registry: Arc<SkillRegistry>,
}

#[async_trait]
impl Tool for SkillTool {
    fn name(&self) -> &'static str {
        "skill"
    }

    fn description(&self) -> &'static str {
        "Load the full body of a skill (a SKILL.md on disk or one provided by a plugin). \
         Call with no name to list the available skills."
    }

    fn schema(&self) -> Value {
        json!({
            "type": "object",
            "additionalProperties": false,
            "properties": {
                "name": {
                    "type": "string",
                    "description": "Skill to load; omit to list every available skill."
                }
            }
        })
    }

    async fn execute(&self, _ctx: &ToolCtx, args: Value) -> Result<ToolOutcome, ToolError> {
        let name = args["name"].as_str().map(str::trim).unwrap_or_default();
        if name.is_empty() {
            return Ok(ToolOutcome {
                content: self.registry.listing(),
                is_error: false,
                files: Vec::new(),
            });
        }
        if let Some(skill) = self.registry.get(name) {
            return Ok(ToolOutcome {
                content: format!("# Skill: {}\n\n{}", skill.name, skill.body),
                is_error: false,
                files: vec![skill.path.display().to_string()],
            });
        }
        let Some(external) = self.registry.external(name) else {
            return Err(ToolError::InvalidArgs(format!("unknown skill '{name}'")));
        };
        // A plugin candidate's body is fetched on demand: it may need a network
        // call on the plugin side, so it never lives in the registry.
        let Some(source) = self.registry.source_slot() else {
            return Err(ToolError::InvalidArgs(format!(
                "skill '{name}' is provided by a plugin but no plugin source is attached"
            )));
        };
        let body = source
            .body(&external)
            .await
            .ok_or_else(|| ToolError::InvalidArgs(format!("unknown skill '{name}'")))?;
        Ok(ToolOutcome {
            content: format!(
                "# Skill: {} (plugin {})\n\n{}",
                external.name, external.provider, body
            ),
            is_error: false,
            files: Vec::new(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dshr_core::SessionId;
    use std::path::Path;
    use tokio_util::sync::CancellationToken;

    fn ctx() -> ToolCtx {
        ToolCtx {
            cwd: PathBuf::from("."),
            session_id: SessionId::new(),
            output_limit: 10_000,
            spill_dir: PathBuf::from(".spills"),
            cancel: CancellationToken::new(),
            prompt: None,
        }
    }

    fn write_skill(base: &Path, name: &str, text: &str) {
        let dir = base.join(name);
        std::fs::create_dir_all(&dir).expect("mkdir");
        std::fs::write(dir.join("SKILL.md"), text).expect("write");
    }

    #[test]
    fn discovers_frontmatter_and_body() {
        let dir = tempfile::tempdir().expect("tempdir");
        write_skill(
            dir.path(),
            "rust",
            "---\nname: rust\ndescription: Rust guidelines\n---\nUse cargo fmt.\n",
        );
        let registry = SkillRegistry::discover(&[dir.path().to_path_buf()]);
        assert_eq!(
            registry.catalog(),
            vec![("rust".into(), "Rust guidelines".into())]
        );
        assert_eq!(registry.get("rust").expect("skill").body, "Use cargo fmt.");
    }

    #[test]
    fn falls_back_to_directory_and_first_line() {
        let dir = tempfile::tempdir().expect("tempdir");
        write_skill(dir.path(), "docs", "Write docs first.\n");
        let registry = SkillRegistry::discover(&[dir.path().to_path_buf()]);
        let skill = registry.get("docs").expect("skill");
        assert_eq!(skill.description, "Write docs first.");
    }

    #[tokio::test]
    async fn skill_tool_returns_body() {
        let dir = tempfile::tempdir().expect("tempdir");
        write_skill(
            dir.path(),
            "rust",
            "---\nname: rust\ndescription: d\n---\nbody",
        );
        let registry = Arc::new(SkillRegistry::discover(&[dir.path().to_path_buf()]));
        let outcome = registry
            .tool()
            .execute(&ctx(), json!({"name": "rust"}))
            .await
            .expect("load");
        assert!(outcome.content.contains("body"));
    }

    struct FakeSource;

    #[async_trait]
    impl ExternalSkills for FakeSource {
        async fn body(&self, skill: &ExternalSkill) -> Option<String> {
            (skill.name == "pluginskill").then(|| "body from the plugin".to_owned())
        }
    }

    fn plugin_skill(name: &str) -> ExternalSkill {
        ExternalSkill {
            provider: "demo#1".to_owned(),
            name: name.to_owned(),
            description: format!("{name} from a plugin"),
            candidate: json!({"id": name}),
        }
    }

    #[test]
    fn plugin_candidates_follow_file_skills_and_never_shadow_them() {
        let dir = tempfile::tempdir().expect("tempdir");
        write_skill(
            dir.path(),
            "rust",
            "---\nname: rust\ndescription: Rust guidelines\n---\nbody",
        );
        let registry = SkillRegistry::discover(&[dir.path().to_path_buf()]);
        registry.set_external(vec![plugin_skill("rust"), plugin_skill("repo:docs")]);

        let catalog = registry.catalog();
        assert_eq!(
            catalog,
            vec![
                ("rust".into(), "Rust guidelines".into()),
                ("repo:docs".into(), "repo:docs from a plugin".into()),
            ]
        );
        assert_eq!(registry.external_count(), 2);
        assert!(!registry.is_empty());
    }

    #[test]
    fn registry_with_only_a_source_is_not_empty() {
        let registry = SkillRegistry::default();
        assert!(registry.is_empty());
        registry.attach_source(Arc::new(FakeSource));
        assert!(!registry.is_empty(), "a source can deliver skills later");
    }

    #[tokio::test]
    async fn skill_tool_lists_and_loads_plugin_skills() {
        let registry = Arc::new(SkillRegistry::default());
        registry.set_external(vec![plugin_skill("pluginskill")]);
        registry.attach_source(Arc::new(FakeSource));

        let listing = registry
            .tool()
            .execute(&ctx(), json!({}))
            .await
            .expect("list");
        assert!(listing.content.contains("pluginskill"));
        assert!(listing.content.contains("demo#1"));

        let outcome = registry
            .tool()
            .execute(&ctx(), json!({"name": "pluginskill"}))
            .await
            .expect("load");
        assert!(outcome.content.contains("body from the plugin"));
        assert!(outcome.content.contains("plugin demo#1"));
    }

    #[tokio::test]
    async fn plugin_skill_without_a_source_is_reported() {
        let registry = Arc::new(SkillRegistry::default());
        registry.set_external(vec![plugin_skill("pluginskill")]);
        let error = registry
            .tool()
            .execute(&ctx(), json!({"name": "pluginskill"}))
            .await
            .expect_err("no source");
        assert!(error.to_string().contains("no plugin source"), "{error}");
    }

    #[tokio::test]
    async fn unknown_skill_is_rejected() {
        let registry = Arc::new(SkillRegistry::default());
        let error = registry
            .tool()
            .execute(&ctx(), json!({"name": "missing"}))
            .await
            .expect_err("missing");
        assert!(matches!(error, ToolError::InvalidArgs(_)));
    }
}

//! One-time import of the legacy `settings.yaml` document (C5.6d).
//!
//! The settings service persists one JSON document at
//! `<home>/cordis/settings.json`.  Installations that predate the JSON document
//! kept the same namespaces in `<home>/cordis/settings.yaml`; this module
//! converts that YAML mapping once, before any sidecar reads the document, and
//! moves the source aside so a later start cannot import it twice.
//!
//! The import is deliberately conservative: an existing `settings.json` always
//! wins (the JSON document is authoritative and may be newer), and a broken
//! YAML file is reported without touching either file.  Anchors are resolved by
//! the loader; an alias the loader leaves unresolved is reported instead of
//! silently importing a half document.

use std::path::{Path, PathBuf};

use serde_json::{Map, Value};
use yaml_rust2::{Yaml, YamlLoader};

use crate::CordisError;

/// Result of one import attempt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LegacyImport {
    /// No legacy file, or the JSON document already exists.
    Nothing,
    /// `settings.yaml` was converted; the source is now at `settings.yaml.imported`.
    Imported { namespaces: usize },
}

/// Import `<home>/cordis/settings.yaml` into `<home>/cordis/settings.json`
/// when the JSON document does not exist yet.
///
/// The JSON write is atomic (`.part` + rename) and 0600 on Unix.  On success
/// the YAML source is renamed to `settings.yaml.imported` (with a numeric
/// suffix if that name is taken), so a restart sees `Nothing`.
pub fn import_legacy_settings(home: &Path) -> Result<LegacyImport, CordisError> {
    let directory = home.join("cordis");
    let json_path = directory.join("settings.json");
    let yaml_path = directory.join("settings.yaml");
    if json_path.exists() || !yaml_path.exists() {
        return Ok(LegacyImport::Nothing);
    }

    let text = std::fs::read_to_string(&yaml_path)
        .map_err(|error| CordisError::Settings(format!("read settings.yaml: {error}")))?;
    let value = parse_yaml(&text)?;
    let namespaces = value
        .as_object()
        .map(serde_json::Map::len)
        .unwrap_or_default();

    let staging = directory.join("settings.json.part");
    let encoded = serde_json::to_vec_pretty(&value)
        .map_err(|error| CordisError::Settings(format!("encode settings.json: {error}")))?;
    if let Err(error) = std::fs::write(&staging, encoded) {
        let _ = std::fs::remove_file(&staging);
        return Err(CordisError::Settings(format!(
            "write {}: {error}",
            staging.display()
        )));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&staging, std::fs::Permissions::from_mode(0o600));
    }
    if let Err(error) = std::fs::rename(&staging, &json_path) {
        let _ = std::fs::remove_file(&staging);
        return Err(CordisError::Settings(format!(
            "install {}: {error}",
            json_path.display()
        )));
    }

    let backup = unique_backup(&yaml_path);
    std::fs::rename(&yaml_path, &backup)
        .map_err(|error| CordisError::Settings(format!("move settings.yaml: {error}")))?;
    Ok(LegacyImport::Imported { namespaces })
}

fn unique_backup(yaml_path: &Path) -> PathBuf {
    let base = yaml_path.with_extension("yaml.imported");
    if !base.exists() {
        return base;
    }
    for index in 1..=1000 {
        let candidate = yaml_path.with_extension(format!("yaml.imported.{index}"));
        if !candidate.exists() {
            return candidate;
        }
    }
    // The fallback only matters for a home with 1000 stale imports; overwriting
    // the last candidate is safer than failing after the JSON was installed.
    yaml_path.with_extension("yaml.imported.1000")
}

fn parse_yaml(text: &str) -> Result<Value, CordisError> {
    let documents = YamlLoader::load_from_str(text)
        .map_err(|error| CordisError::Settings(format!("parse settings.yaml: {error}")))?;
    let document = match documents.as_slice() {
        [] => return Err(CordisError::Settings("settings.yaml is empty".into())),
        [document] => document,
        _ => {
            return Err(CordisError::Settings(
                "settings.yaml must contain exactly one document".into(),
            ));
        }
    };
    if !matches!(document, Yaml::Hash(_)) {
        return Err(CordisError::Settings(
            "settings.yaml must be a mapping of settings namespaces".into(),
        ));
    }
    yaml_to_json(document)
}

fn yaml_to_json(value: &Yaml) -> Result<Value, CordisError> {
    match value {
        Yaml::Null => Ok(Value::Null),
        Yaml::Boolean(value) => Ok(Value::Bool(*value)),
        Yaml::Integer(value) => Ok(Value::Number((*value).into())),
        Yaml::Real(text) => {
            let number: f64 = text
                .trim()
                .parse()
                .map_err(|_| CordisError::Settings(format!("invalid real '{text}'")))?;
            let number = serde_json::Number::from_f64(number)
                .ok_or_else(|| CordisError::Settings(format!("non-finite real '{text}'")))?;
            Ok(Value::Number(number))
        }
        Yaml::String(text) => Ok(Value::String(text.clone())),
        Yaml::Array(items) => items
            .iter()
            .map(yaml_to_json)
            .collect::<Result<Vec<_>, _>>()
            .map(Value::Array),
        Yaml::Hash(entries) => {
            let mut object = Map::new();
            for (key, entry) in entries {
                let key = key.as_str().ok_or_else(|| {
                    CordisError::Settings(
                        "settings.yaml keys must be strings (namespace names)".into(),
                    )
                })?;
                object.insert(key.to_owned(), yaml_to_json(entry)?);
            }
            Ok(Value::Object(object))
        }
        Yaml::Alias(_) => Err(CordisError::Settings(
            "settings.yaml aliases are not supported; expand them before importing".into(),
        )),
        Yaml::BadValue => Err(CordisError::Settings(
            "invalid value in settings.yaml".into(),
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn home(document: &str) -> tempfile::TempDir {
        let directory = tempfile::tempdir().expect("tempdir");
        std::fs::create_dir_all(directory.path().join("cordis")).expect("cordis dir");
        std::fs::write(directory.path().join("cordis/settings.yaml"), document)
            .expect("settings.yaml");
        directory
    }

    #[test]
    fn imports_nested_scalars_arrays_and_nulls() {
        let directory = home(
            "settings-demo:\n  level: debug\n  retries: 3\n  enabled: true\n  ratio: 0.5\n  tags: [a, b]\n  empty: null\n",
        );
        let imported = import_legacy_settings(directory.path()).expect("import");
        assert_eq!(imported, LegacyImport::Imported { namespaces: 1 });
        let json = std::fs::read_to_string(directory.path().join("cordis/settings.json"))
            .expect("settings.json");
        let value: Value = serde_json::from_str(&json).expect("json");
        assert_eq!(value["settings-demo"]["level"], "debug");
        assert_eq!(value["settings-demo"]["retries"], 3);
        assert_eq!(value["settings-demo"]["enabled"], true);
        assert_eq!(value["settings-demo"]["ratio"], 0.5);
        assert_eq!(value["settings-demo"]["tags"][1], "b");
        assert!(value["settings-demo"]["empty"].is_null());
        assert!(
            directory
                .path()
                .join("cordis/settings.yaml.imported")
                .exists()
        );
        assert!(!directory.path().join("cordis/settings.yaml").exists());
        // A second start must not import twice.
        assert_eq!(
            import_legacy_settings(directory.path()).expect("second import"),
            LegacyImport::Nothing
        );
    }

    #[test]
    fn existing_json_wins_and_yaml_is_left_alone() {
        let directory = home("settings-demo:\n  level: debug\n");
        std::fs::write(
            directory.path().join("cordis/settings.json"),
            r#"{"settings-demo":{"level":"info"}}"#,
        )
        .expect("json");
        assert_eq!(
            import_legacy_settings(directory.path()).expect("import"),
            LegacyImport::Nothing
        );
        let json =
            std::fs::read_to_string(directory.path().join("cordis/settings.json")).expect("json");
        assert!(json.contains("info"), "{json}");
        assert!(directory.path().join("cordis/settings.yaml").exists());
    }

    #[test]
    fn broken_yaml_is_reported_without_installing_a_document() {
        let directory = home("settings-demo: [1, 2\n");
        let error = import_legacy_settings(directory.path()).expect_err("parse error");
        assert!(format!("{error}").contains("parse"), "{error}");
        assert!(!directory.path().join("cordis/settings.json").exists());
        assert!(directory.path().join("cordis/settings.yaml").exists());
    }

    #[test]
    fn anchors_are_resolved_and_sequences_are_rejected() {
        let directory = home("base: &base\n  level: debug\ncopy: *base\n");
        let imported = import_legacy_settings(directory.path()).expect("anchors");
        assert_eq!(imported, LegacyImport::Imported { namespaces: 2 });
        let json = std::fs::read_to_string(directory.path().join("cordis/settings.json"))
            .expect("settings.json");
        let value: Value = serde_json::from_str(&json).expect("json");
        assert_eq!(value["copy"]["level"], "debug");

        let directory = home("- one\n- two\n");
        let error = import_legacy_settings(directory.path()).expect_err("sequence");
        assert!(format!("{error}").contains("mapping"), "{error}");
    }
}

//! Discovery of a plugin's browser half.
//!
//! Reads `dsh.client` from `package.json` and resolves the bundle entry, then
//! confines both the bundle and every asset read to the plugin package. The
//! platform is strictly `web`; a plugin without a browser half is reported, not
//! silently skipped.

use std::path::{Path, PathBuf};

use crate::CordisPluginSpec;

use super::{BundleMode, HOST_MODULES};

/// A plugin's browser half, resolved to a concrete bundle file.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct ClientHalf {
    /// Plugin name from the config.
    pub name: String,
    /// npm package name from `package.json`, when present.
    pub package: Option<String>,
    pub platform: String,
    /// Load the bundle even when the shell never opens its panel.
    pub immediately: bool,
    /// Activation ordering hints from `dsh.client.inject` (kept as metadata).
    pub inject: Vec<String>,
    /// Bundle path relative to the package directory, for display.
    pub entry: String,
    /// How to deliver the bundle into the frame.
    pub bundle: BundleMode,
    /// Optional plugin-provided runtime script (`dsh.client.runtime`), executed
    /// before the bundle. It is the plugin's own module table: it may publish
    /// `window.__DSHR_MODULES__` so bundles built against the reference
    /// `__ModuleLoader__`/`require` contract can resolve e.g. a bundled React.
    pub runtime: Option<String>,
    /// Module ids the half expects from the shared host runtime
    /// (`dsh.client.host_modules`); non-empty means the host page loads the
    /// versioned host module table before the bundle.
    pub host_modules: Vec<String>,
    /// Absolute, canonicalized runtime path (confined to the package).
    #[serde(skip)]
    pub runtime_path: Option<PathBuf>,
    /// Absolute, canonicalized bundle path.
    #[serde(skip)]
    pub path: PathBuf,
    /// Canonical package directory (asset reads are confined to it).
    #[serde(skip)]
    pub directory: PathBuf,
}

#[derive(Debug, thiserror::Error)]
pub enum ClientHalfError {
    #[error("plugin '{0}' has no package.json")]
    MissingManifest(String),

    #[error("plugin '{0}' declares no dsh.client browser half")]
    NoClientHalf(String),

    #[error("plugin '{0}': {1}")]
    Io(String, String),

    #[error("plugin '{0}': {1}")]
    Invalid(String, String),
}

/// Resolves the browser bundle declared by a plugin package.
///
/// Looks for `dsh.client.entry` first, then the `exports["./client"]` target
/// (browser/import/default/require keys, in that order).
pub fn discover_client_half(spec: &CordisPluginSpec) -> Result<ClientHalf, ClientHalfError> {
    let name = spec.name.clone();
    let directory = spec.package_dir();
    let manifest_path = directory.join("package.json");
    let text = std::fs::read_to_string(&manifest_path).map_err(|_| {
        ClientHalfError::MissingManifest(format!("{} ({})", name, manifest_path.display()))
    })?;
    let manifest: serde_json::Value = serde_json::from_str(&text).map_err(|error| {
        ClientHalfError::Invalid(name.clone(), format!("package.json: {error}"))
    })?;
    let client = manifest
        .get("dsh")
        .and_then(|dsh| dsh.get("client"))
        .ok_or_else(|| ClientHalfError::NoClientHalf(name.clone()))?;
    let client = client.as_object().ok_or_else(|| {
        ClientHalfError::Invalid(name.clone(), "dsh.client must be an object".into())
    })?;

    let platform = client
        .get("platform")
        .and_then(serde_json::Value::as_str)
        .unwrap_or("web")
        .to_owned();
    if platform != "web" {
        return Err(ClientHalfError::Invalid(
            name.clone(),
            format!("dsh.client.platform '{platform}' is not supported (expected 'web')"),
        ));
    }

    let declared = client
        .get("entry")
        .and_then(serde_json::Value::as_str)
        .map(ToOwned::to_owned)
        .or_else(|| {
            manifest
                .get("exports")
                .and_then(|exports| export_target(exports.get("./client")?))
        })
        .ok_or_else(|| {
            ClientHalfError::Invalid(
                name.clone(),
                "dsh.client needs an entry or an exports[\"./client\"] target".into(),
            )
        })?;

    let relative = Path::new(&declared);
    if relative.is_absolute()
        || relative.components().any(|part| {
            matches!(
                part,
                std::path::Component::ParentDir | std::path::Component::RootDir
            )
        })
    {
        return Err(ClientHalfError::Invalid(
            name.clone(),
            format!("client entry '{declared}' must be package-relative"),
        ));
    }
    let path = directory.join(relative);
    let canonical_root = std::fs::canonicalize(&directory).map_err(|error| {
        ClientHalfError::Io(name.clone(), format!("{}: {error}", directory.display()))
    })?;
    let canonical = std::fs::canonicalize(&path).map_err(|error| {
        ClientHalfError::Io(
            name.clone(),
            format!("client entry {}: {error}", path.display()),
        )
    })?;
    if !canonical.starts_with(&canonical_root) {
        return Err(ClientHalfError::Invalid(
            name.clone(),
            format!("client entry '{declared}' escapes the plugin package"),
        ));
    }
    if !canonical.is_file() {
        return Err(ClientHalfError::Invalid(
            name.clone(),
            format!("client entry '{declared}' is not a file"),
        ));
    }

    let bundle = match client
        .get("bundle")
        .and_then(serde_json::Value::as_str)
        .unwrap_or("auto")
    {
        "inline" => BundleMode::Inline,
        "assets" => BundleMode::Assets,
        _ => {
            // A bundle with relative specifiers cannot be inlined: blob URLs
            // have no base for `./chunk.js`. Detect that instead of making
            // every author declare a mode.
            let text = std::fs::read_to_string(&canonical)
                .map(|text| text.chars().take(2 * 1024 * 1024).collect::<String>())
                .unwrap_or_default();
            if declares_relative_imports(&text) {
                BundleMode::Assets
            } else {
                BundleMode::Inline
            }
        }
    };

    // `dsh.client.host_modules` opts into the shared host module table (tier B):
    // every requested id must be one the host runtime provides. The array is
    // deduplicated but keeps the declared order for display.
    let host_modules = match client.get("host_modules") {
        None => Vec::new(),
        Some(value) => {
            let list = value.as_array().ok_or_else(|| {
                ClientHalfError::Invalid(
                    name.clone(),
                    "dsh.client.host_modules must be an array of module ids".into(),
                )
            })?;
            let mut modules: Vec<String> = Vec::new();
            for entry in list {
                let id = entry.as_str().ok_or_else(|| {
                    ClientHalfError::Invalid(
                        name.clone(),
                        "dsh.client.host_modules entries must be strings".into(),
                    )
                })?;
                if !HOST_MODULES.contains(&id) {
                    return Err(ClientHalfError::Invalid(
                        name.clone(),
                        format!(
                            "host module '{id}' is not provided by the host (known: {})",
                            HOST_MODULES.join(", ")
                        ),
                    ));
                }
                if !modules.iter().any(|seen| seen == id) {
                    modules.push(id.to_owned());
                }
            }
            modules
        }
    };

    // `dsh.client.runtime` is a classic script shipped with the half. It runs
    // before the bundle in the same sandboxed document and is the plugin's own
    // module table (a bundled React, a mini framework, ...). Path rules are the
    // same as for the bundle: package-relative, existing, confined to the package.
    let runtime = match client.get("runtime") {
        None => None,
        Some(value) => {
            let declared = value.as_str().ok_or_else(|| {
                ClientHalfError::Invalid(
                    name.clone(),
                    "dsh.client.runtime must be a package-relative string".into(),
                )
            })?;
            let relative = Path::new(declared);
            if declared.is_empty()
                || relative.is_absolute()
                || relative.components().any(|part| {
                    matches!(
                        part,
                        std::path::Component::ParentDir | std::path::Component::RootDir
                    )
                })
            {
                return Err(ClientHalfError::Invalid(
                    name.clone(),
                    format!("client runtime '{declared}' must be package-relative"),
                ));
            }
            let path = directory.join(relative);
            let canonical = std::fs::canonicalize(&path).map_err(|error| {
                ClientHalfError::Io(
                    name.clone(),
                    format!("client runtime {}: {error}", path.display()),
                )
            })?;
            if !canonical.starts_with(&canonical_root) {
                return Err(ClientHalfError::Invalid(
                    name.clone(),
                    format!("client runtime '{declared}' escapes the plugin package"),
                ));
            }
            if !canonical.is_file() {
                return Err(ClientHalfError::Invalid(
                    name.clone(),
                    format!("client runtime '{declared}' is not a file"),
                ));
            }
            Some((declared.trim_start_matches("./").to_owned(), canonical))
        }
    };

    Ok(ClientHalf {
        name,
        host_modules,
        runtime: runtime.as_ref().map(|(relative, _)| relative.clone()),
        runtime_path: runtime.map(|(_, path)| path),
        package: manifest
            .get("name")
            .and_then(serde_json::Value::as_str)
            .map(ToOwned::to_owned),
        platform,
        immediately: client
            .get("immediately")
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(false),
        inject: client
            .get("inject")
            .and_then(serde_json::Value::as_array)
            .map(|entries| {
                entries
                    .iter()
                    .filter_map(serde_json::Value::as_str)
                    .map(ToOwned::to_owned)
                    .collect()
            })
            .unwrap_or_default(),
        entry: relative
            .to_string_lossy()
            .trim_start_matches("./")
            .to_owned(),
        bundle,
        path: canonical,
        directory: canonical_root,
    })
}

/// True when the bundle references a sibling file, i.e. cannot be inlined as a
/// single blob module.
#[must_use]
pub fn declares_relative_imports(source: &str) -> bool {
    const SPECIFIERS: [&str; 12] = [
        "from \"./",
        "from './",
        "from \"../",
        "from '../",
        "import(\"./",
        "import('./",
        "import(\"../",
        "import('../",
        "require(\"./",
        "require('./",
        "require(\"../",
        "require('../",
    ];
    SPECIFIERS
        .iter()
        .any(|specifier| source.contains(specifier))
}

/// Resolves a capability-addressed asset path inside the plugin package.
pub fn resolve_asset(half: &ClientHalf, relative: &str) -> Result<PathBuf, ClientHalfError> {
    let relative = Path::new(relative);
    if relative.is_absolute()
        || relative.components().any(|part| {
            matches!(
                part,
                std::path::Component::ParentDir | std::path::Component::RootDir
            )
        })
    {
        return Err(ClientHalfError::Invalid(
            half.name.clone(),
            format!("asset '{relative:?}' must be package-relative"),
        ));
    }
    let path = half.directory.join(relative);
    let canonical = std::fs::canonicalize(&path).map_err(|error| {
        ClientHalfError::Io(
            half.name.clone(),
            format!("asset {}: {error}", path.display()),
        )
    })?;
    if !canonical.starts_with(&half.directory) || !canonical.is_file() {
        return Err(ClientHalfError::Invalid(
            half.name.clone(),
            format!("asset '{relative:?}' escapes the plugin package"),
        ));
    }
    Ok(canonical)
}

/// Follows an `exports` target: a string, or an object whose `browser`,
/// `import`, `default` or `require` key holds the actual path.
fn export_target(value: &serde_json::Value) -> Option<String> {
    if let Some(text) = value.as_str() {
        return Some(text.to_owned());
    }
    let object = value.as_object()?;
    for key in ["browser", "import", "default", "require"] {
        if let Some(target) = object.get(key).and_then(export_target) {
            return Some(target);
        }
    }
    None
}

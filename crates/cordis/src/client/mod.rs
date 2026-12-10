//! Client-half discovery for Cordis/npm plugins.
//!
//! The reference implementation publishes browser UI with `dsh.client` metadata
//! in `package.json` (`platform: "web"`, optional `immediately`/`inject`) plus a
//! `./client` export. `dshr` keeps the metadata but not the React module graph:
//! the host serves the bundle into a sandboxed iframe and the bundle talks to
//! the shell over the `postMessage` bridge in [`BRIDGE_JS`] (ADR-013 §5).
//!
//! Discovery is deliberately strict: the bundle must live inside the plugin
//! package, must be a file, and the platform must be `web`.

/// The bridge runtime embedded into every plugin host page.
pub const BRIDGE_JS: &str = include_str!("bridge.js");

/// Generated DSH client slot catalog (122 declared slots: kind/scope/framework
/// standard kit), trimmed from the reference repository's
/// `cordis-client-runner/src/client/slot-catalog.ts`. The host page publishes it
/// as `window.__DSHR_SLOT_META__`, and the bridge validates registrations against
/// it exactly like the reference SlotCore.
pub const SLOT_CATALOG_JSON: &str = include_str!("slot-catalog.json");

mod page;

pub use page::{host_page, host_page_assets};

/// How the browser half is delivered into the frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum BundleMode {
    /// One self-contained file, base64-inlined; the frame makes no requests.
    Inline,
    /// A module graph fetched from a capability-addressed asset route, so
    /// relative imports and dynamic chunks resolve as the bundler emitted them.
    Assets,
}

/// Which job a client frame performs in the shell.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum FrameMode {
    /// One hidden frame per client half: publish registrations, render on command.
    #[default]
    Registry,
    /// One frame per slot registration: render exactly the requested registration.
    Slot,
}

/// Per-frame bridge configuration embedded into the generated host page.
///
/// The shell builds one for every frame it creates. `frame` is the opaque token
/// echoed by every bridge message, while the slot fields are only used by slot
/// mode; `context` stays a JSON string until the bridge parses it into the
/// render props.
#[derive(Debug, Clone, Default, PartialEq, serde::Serialize)]
pub struct FrameSpec {
    pub frame: String,
    pub mode: FrameMode,
    pub slot: String,
    pub id: String,
    pub context: String,
    /// Owner props supplied by the shell render site (reference `renderSlot`
    /// owner share), serialized as a JSON object string.
    pub owner_props: String,
    pub theme: String,
}

/// Version of the host-provided module-table runtime (tier B PoC).
///
/// The Web UI serves exactly this versioned artifact at [`host_runtime_url`] with
/// an immutable cache header, so every frame references one URL and the browser
/// downloads React once per page instead of each half embedding its own copy.
pub const HOST_RUNTIME_VERSION: &str = "18.3.1";

/// Module ids the shared host runtime publishes in `window.__DSHR_MODULES__`.
pub const HOST_MODULES: [&str; 7] = [
    "react",
    "react/jsx-runtime",
    "react/jsx-dev-runtime",
    "react-dom",
    "react-dom/client",
    "@deepseek-ai/dsh-client-ui-primitives",
    "@deepseek-ai/dsh-client-store",
];

/// URL of the shared host runtime, relative to the server origin.
#[must_use]
pub fn host_runtime_url() -> String {
    format!("/v1/runtime/react-{HOST_RUNTIME_VERSION}.js")
}

/// Extra scripts a host page runs before the plugin bundle, in this order:
/// host-provided module table, then the half's own runtime (which may override
/// entries), then the bundle itself.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PageRuntime<'a> {
    /// Same-origin URL of the shared host module table (`dsh.client.host_modules`).
    pub shared: Option<&'a str>,
    /// Plugin-shipped module table source (`dsh.client.runtime`).
    pub plugin: Option<&'a [u8]>,
}

mod discovery;

pub use discovery::{
    ClientHalf, ClientHalfError, declares_relative_imports, discover_client_half, resolve_asset,
};

#[cfg(test)]
mod tests {
    use super::*;
    use crate::CordisPluginSpec;
    use dshr_config::CordisGrants;
    use std::path::Path;

    fn package(dir: &Path, manifest: &str, files: &[(&str, &str)]) -> CordisPluginSpec {
        std::fs::write(dir.join("package.json"), manifest).expect("manifest");
        for (name, contents) in files {
            let path = dir.join(name);
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent).expect("parent");
            }
            std::fs::write(path, contents).expect("bundle");
        }
        CordisPluginSpec {
            name: "demo".into(),
            entry: dir.to_path_buf(),
            root: dir.to_path_buf(),
            env: Default::default(),
            grants: CordisGrants::default(),
        }
    }

    #[test]
    fn resolves_dsh_client_entry() {
        let dir = tempfile::tempdir().expect("tempdir");
        let spec = package(
            dir.path(),
            r#"{"name":"@acme/demo","dsh":{"client":{"platform":"web","entry":"dist/client.js","immediately":true,"inject":["other"]}}}"#,
            &[("dist/client.js", "export default () => {}")],
        );
        let half = discover_client_half(&spec).expect("client half");
        assert_eq!(half.package.as_deref(), Some("@acme/demo"));
        assert_eq!(half.entry, "dist/client.js");
        assert!(half.immediately);
        assert_eq!(half.inject, vec!["other".to_owned()]);
        assert!(half.path.is_absolute());
    }

    #[test]
    fn resolves_the_plugin_runtime_script() {
        let dir = tempfile::tempdir().expect("tempdir");
        let spec = package(
            dir.path(),
            r#"{"name":"demo","dsh":{"client":{"platform":"web","entry":"client.js","runtime":"runtime/modules.js"}}}"#,
            &[
                ("client.js", "export default 1;"),
                ("runtime/modules.js", "window.__DSHR_MODULES__ = {};"),
            ],
        );
        let half = discover_client_half(&spec).expect("client half");
        assert_eq!(half.runtime.as_deref(), Some("runtime/modules.js"));
        let runtime = half.runtime_path.as_ref().expect("runtime path");
        assert!(runtime.ends_with("runtime/modules.js"), "{runtime:?}");
        assert!(runtime.is_absolute(), "{runtime:?}");
    }

    #[test]
    fn rejects_a_runtime_outside_the_package() {
        let dir = tempfile::tempdir().expect("tempdir");
        let outside = tempfile::tempdir().expect("outside");
        std::fs::write(outside.path().join("modules.js"), "window.x = 1;").expect("outside");
        let spec = package(
            dir.path(),
            r#"{"name":"demo","dsh":{"client":{"platform":"web","entry":"client.js","runtime":"../modules.js"}}}"#,
            &[("client.js", "export default 1;")],
        );
        let error = discover_client_half(&spec).expect_err("traversal rejected");
        assert!(
            matches!(error, ClientHalfError::Invalid(_, ref message) if message.contains("package-relative")),
            "{error}"
        );
    }

    #[test]
    fn resolves_host_modules_from_the_shared_runtime() {
        let dir = tempfile::tempdir().expect("tempdir");
        let spec = package(
            dir.path(),
            r#"{"name":"demo","dsh":{"client":{"platform":"web","entry":"client.js","host_modules":["react","react-dom/client","react"]}}}"#,
            &[("client.js", "export default 1;")],
        );
        let half = discover_client_half(&spec).expect("client half");
        assert_eq!(
            half.host_modules,
            vec!["react".to_owned(), "react-dom/client".to_owned()]
        );
        assert!(
            half.runtime.is_none(),
            "host modules are not a shipped runtime"
        );
    }

    #[test]
    fn accepts_the_design_system_primitives_shim() {
        let dir = tempfile::tempdir().expect("tempdir");
        let spec = package(
            dir.path(),
            r#"{"name":"demo","dsh":{"client":{"platform":"web","entry":"client.js","host_modules":["react","@deepseek-ai/dsh-client-ui-primitives"]}}}"#,
            &[("client.js", "export default 1;")],
        );
        let half = discover_client_half(&spec).expect("client half");
        assert!(
            half.host_modules
                .iter()
                .any(|id| id == "@deepseek-ai/dsh-client-ui-primitives"),
            "{:?}",
            half.host_modules
        );
    }

    #[test]
    fn rejects_a_host_module_the_host_does_not_provide() {
        let dir = tempfile::tempdir().expect("tempdir");
        let spec = package(
            dir.path(),
            r#"{"name":"demo","dsh":{"client":{"platform":"web","entry":"client.js","host_modules":["react","vue"]}}}"#,
            &[("client.js", "export default 1;")],
        );
        let error = discover_client_half(&spec).expect_err("unknown module rejected");
        assert!(
            matches!(error, ClientHalfError::Invalid(_, ref message) if message.contains("not provided by the host")),
            "{error}"
        );
    }

    #[test]
    fn falls_back_to_the_client_export() {
        let dir = tempfile::tempdir().expect("tempdir");
        let spec = package(
            dir.path(),
            r#"{"name":"demo","dsh":{"client":{"platform":"web"}},"exports":{"./client":{"browser":"./browser.js","default":"./node.js"}}}"#,
            &[("browser.js", "export default () => {}"), ("node.js", "")],
        );
        let half = discover_client_half(&spec).expect("client half");
        assert_eq!(half.entry, "browser.js");
        assert!(!half.immediately);
    }

    #[test]
    fn rejects_paths_outside_the_package() {
        let dir = tempfile::tempdir().expect("tempdir");
        std::fs::write(dir.path().join("package.json"), r#"{"name":"demo"}"#).expect("manifest");
        let outside = tempfile::tempdir().expect("outside");
        std::fs::write(outside.path().join("evil.js"), "export default 1").expect("evil");
        let spec = package(
            dir.path(),
            r#"{"name":"demo","dsh":{"client":{"platform":"web","entry":"../evil.js"}}}"#,
            &[],
        );
        let error = discover_client_half(&spec).expect_err("traversal rejected");
        assert!(
            matches!(error, ClientHalfError::Invalid(_, ref message) if message.contains("package-relative")),
            "{error}"
        );
    }

    #[test]
    fn rejects_non_web_platform_and_missing_manifest() {
        let dir = tempfile::tempdir().expect("tempdir");
        let spec = package(
            dir.path(),
            r#"{"name":"demo","dsh":{"client":{"platform":"desktop","entry":"client.js"}}}"#,
            &[("client.js", "")],
        );
        assert!(matches!(
            discover_client_half(&spec),
            Err(ClientHalfError::Invalid(_, _))
        ));

        let empty = tempfile::tempdir().expect("empty");
        let spec = CordisPluginSpec {
            name: "missing".into(),
            entry: empty.path().to_path_buf(),
            root: empty.path().to_path_buf(),
            env: Default::default(),
            grants: CordisGrants::default(),
        };
        assert!(matches!(
            discover_client_half(&spec),
            Err(ClientHalfError::MissingManifest(_))
        ));
    }

    #[test]
    fn rejects_plugins_without_a_client_half() {
        let dir = tempfile::tempdir().expect("tempdir");
        let spec = package(dir.path(), r#"{"name":"host-only"}"#, &[]);
        assert!(matches!(
            discover_client_half(&spec),
            Err(ClientHalfError::NoClientHalf(_))
        ));
    }
}

#[cfg(test)]
mod host_page_tests {
    use super::*;
    use std::path::PathBuf;

    fn half(name: &str) -> ClientHalf {
        ClientHalf {
            name: name.to_owned(),
            package: Some("@acme/demo".into()),
            platform: "web".into(),
            immediately: false,
            inject: Vec::new(),
            entry: "dist/client.js".into(),
            bundle: BundleMode::Inline,
            runtime: None,
            runtime_path: None,
            host_modules: Vec::new(),
            path: PathBuf::from("/tmp/client.js"),
            directory: PathBuf::from("/tmp"),
        }
    }

    fn registry(theme: &str) -> FrameSpec {
        FrameSpec {
            frame: "registry:demo".into(),
            theme: theme.into(),
            ..FrameSpec::default()
        }
    }

    #[test]
    fn host_page_inlines_the_bridge_and_escapes_values() {
        let page = host_page(
            &half("de\"mo<script>"),
            b"export default 1;",
            &registry("light"),
            PageRuntime::default(),
        );
        assert!(page.contains("dshr-client")); // bridge protocol namespace
        assert!(page.contains("data-theme=\"light\""), "{page}");
        assert!(page.contains("de\\\"mo\\u003cscript>"), "{page}");
        assert!(page.contains("ZXhwb3J0IGRlZmF1bHQgMTs="), "{page}"); // base64 bundle
        assert!(
            page.contains("__DSHR_PLUGIN__ = \"de\\\"mo\\u003cscript>\""),
            "{page}"
        );
        assert!(!page.contains("de\"mo<script>"), "{page}");
    }

    #[test]
    fn host_page_injects_the_plugin_runtime_before_the_bundle() {
        let page = host_page(
            &half("demo"),
            b"export default 1;",
            &registry("dark"),
            PageRuntime {
                plugin: Some(b"window.__DSHR_MODULES__ = { framework: {} };"),
                ..PageRuntime::default()
            },
        );
        assert!(page.contains("dshr plugin runtime"), "{page}");
        let runtime_at = page.find("dshr plugin runtime").expect("runtime marker");
        let bundle_at = page.find("const url = ").expect("bundle loader");
        assert!(runtime_at < bundle_at, "runtime must run before the bundle");
        assert!(
            page.contains("Object.prototype.hasOwnProperty.call(modules, specifier)"),
            "{page}"
        );
    }

    #[test]
    fn host_page_loads_the_shared_runtime_before_the_plugin_runtime() {
        let page = host_page(
            &half("demo"),
            b"export default 1;",
            &registry("dark"),
            PageRuntime {
                shared: Some("/v1/runtime/react-18.3.1.js"),
                plugin: Some(b"window.__DSHR_MODULES__ = { custom: {} };"),
            },
        );
        assert!(
            page.contains(r#"<script src="/v1/runtime/react-18.3.1.js" data-dshr-shared-runtime="1"></script>"#),
            "{page}"
        );
        let shared_at = page
            .find("data-dshr-shared-runtime")
            .expect("shared runtime");
        let plugin_at = page.find("dshr plugin runtime").expect("plugin runtime");
        let bundle_at = page.find("const url = ").expect("bundle loader");
        assert!(
            shared_at < plugin_at,
            "shared runtime runs before the plugin runtime"
        );
        assert!(
            plugin_at < bundle_at,
            "plugin runtime runs before the bundle"
        );
    }

    #[test]
    fn host_page_omits_the_shared_runtime_when_not_requested() {
        let page = host_page(
            &half("demo"),
            b"",
            &FrameSpec::default(),
            PageRuntime::default(),
        );
        assert!(!page.contains("data-dshr-shared-runtime"), "{page}");
        assert!(!page.contains("/v1/runtime/"), "{page}");
    }

    #[test]
    fn host_page_without_a_runtime_keeps_the_module_table_error() {
        let page = host_page(
            &half("demo"),
            b"",
            &FrameSpec::default(),
            PageRuntime::default(),
        );
        assert!(!page.contains("dshr plugin runtime"), "{page}");
        assert!(
            page.contains("declare dsh.client.runtime to ship your own module table"),
            "{page}"
        );
    }

    #[test]
    fn host_page_embeds_the_registry_config() {
        let page = host_page(
            &half("demo"),
            b"export default 1;",
            &registry("dark"),
            PageRuntime::default(),
        );
        assert!(page.contains("window.__DSHR_FRAME__ = "), "{page}");
        assert!(page.contains("\"plugin\":\"demo\""), "{page}");
        assert!(page.contains("\"frame\":\"registry:demo\""), "{page}");
        assert!(page.contains("\"mode\":\"registry\""), "{page}");
        assert!(page.contains("\"theme\":\"dark\""), "{page}");
        assert!(page.contains("data-theme=\"dark\""), "{page}");
        // The slot-only fields stay empty for a registry frame.
        assert!(page.contains("\"slot\":\"\""), "{page}");
        assert!(page.contains("\"id\":\"\""), "{page}");
        assert!(page.contains("\"context\":\"\""), "{page}");
        assert!(page.contains("__frameActivated"), "{page}");
        // A default spec is a registry frame in dark mode: the pre-v1.2 API had
        // only a theme, so the old call sites map onto these defaults.
        let default_page = host_page(
            &half("demo"),
            b"",
            &FrameSpec::default(),
            PageRuntime::default(),
        );
        assert!(
            default_page.contains("\"mode\":\"registry\""),
            "{default_page}"
        );
        assert!(
            default_page.contains("data-theme=\"dark\""),
            "{default_page}"
        );
    }

    #[test]
    fn host_page_embeds_the_slot_config() {
        let spec = FrameSpec {
            frame: "slot:demo:demo-panel:0".into(),
            mode: FrameMode::Slot,
            slot: "panel".into(),
            id: "demo-panel".into(),
            context: r#"{"index":0}"#.into(),
            owner_props: String::new(),
            theme: "dark".into(),
        };
        let page = host_page(
            &half("demo"),
            b"export default 1;",
            &spec,
            PageRuntime::default(),
        );
        assert!(page.contains("\"mode\":\"slot\""), "{page}");
        assert!(
            page.contains("\"frame\":\"slot:demo:demo-panel:0\""),
            "{page}"
        );
        assert!(page.contains("\"slot\":\"panel\""), "{page}");
        assert!(page.contains("\"id\":\"demo-panel\""), "{page}");
        // `context` is a JSON string inside the config; the bridge parses it.
        assert!(page.contains(r#""context":"{\"index\":0}""#), "{page}");
    }

    #[test]
    fn host_page_escapes_script_breakers_in_the_config() {
        let spec = FrameSpec {
            frame: "slot:demo:x".into(),
            mode: FrameMode::Slot,
            slot: "panel".into(),
            id: "x</script><script>alert(1)</script>".into(),
            context: r#"{"html":"</script>"}"#.into(),
            owner_props: String::new(),
            theme: "light".into(),
        };
        let page = host_page(&half("demo"), b"", &spec, PageRuntime::default());
        // Every config value survives serialization without closing the script.
        assert!(!page.contains("x</script>"), "{page}");
        assert!(!page.contains(r#"{"html":"</script>"}"#), "{page}");
        assert!(page.contains(r"\u003c/script"), "{page}");
        assert!(page.contains("x\\u003c/script>"), "{page}");
        assert!(page.contains("data-theme=\"light\""), "{page}");
    }

    #[test]
    fn frame_spec_serializes_with_snake_case_modes() {
        let spec = FrameSpec {
            frame: "slot:demo:x:0".into(),
            mode: FrameMode::Slot,
            slot: "settings.section".into(),
            id: "x".into(),
            context: r#"{"a":1}"#.into(),
            owner_props: String::new(),
            theme: "dark".into(),
        };
        let value = serde_json::to_value(&spec).expect("serialize");
        assert_eq!(value["mode"], "slot");
        assert_eq!(value["frame"], "slot:demo:x:0");
        assert_eq!(value["context"], r#"{"a":1}"#);
        let default = serde_json::to_value(FrameSpec::default()).expect("serialize");
        assert_eq!(default["mode"], "registry");
        assert_eq!(FrameMode::default(), FrameMode::Registry);
        assert_eq!(
            default,
            serde_json::json!({
                "frame": "",
                "mode": "registry",
                "slot": "",
                "id": "",
                "context": "",
                "owner_props": "",
                "theme": "",
            })
        );
    }

    #[test]
    fn asset_host_page_imports_the_capability_url() {
        let mut half = half("demo");
        half.bundle = BundleMode::Assets;
        let page = host_page_assets(
            &half,
            "/v1/plugins/demo/asset/cap123",
            &registry("dark"),
            PageRuntime::default(),
        );
        assert!(page.contains("/v1/plugins/demo/asset/cap123"), "{page}");
        assert!(page.contains("encodeURI(\"dist/client.js\")"), "{page}");
        assert!(!page.contains("atob("), "{page}");
        assert!(!page.contains("revokeObjectURL"), "{page}");
        assert!(page.contains("data-theme=\"dark\""), "{page}");
        assert!(page.contains("\"frame\":\"registry:demo\""), "{page}");
    }
}

#[cfg(test)]
mod bundle_mode_tests {
    use super::*;
    use crate::CordisPluginSpec;

    fn package(dir: &std::path::Path, manifest: &str, files: &[(&str, &str)]) {
        std::fs::write(dir.join("package.json"), manifest).expect("manifest");
        for (name, contents) in files {
            let path = dir.join(name);
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent).expect("parent");
            }
            std::fs::write(path, contents).expect("asset");
        }
    }

    fn spec(dir: &std::path::Path) -> CordisPluginSpec {
        CordisPluginSpec {
            name: "demo".into(),
            entry: dir.to_path_buf(),
            root: dir.to_path_buf(),
            env: Default::default(),
            grants: crate::CordisGrants::default(),
        }
    }

    const MANIFEST: &str =
        r#"{"name":"demo","dsh":{"client":{"platform":"web","entry":"client.js"}}}"#;

    #[test]
    fn a_single_file_bundle_is_inlined() {
        let dir = tempfile::tempdir().expect("tempdir");
        package(
            dir.path(),
            MANIFEST,
            &[(
                "client.js",
                "export default function (ctx) { ctx.slots.list(); }",
            )],
        );
        let half = discover_client_half(&spec(dir.path())).expect("half");
        assert_eq!(half.bundle, BundleMode::Inline);
    }

    #[test]
    fn relative_imports_switch_to_assets() {
        let dir = tempfile::tempdir().expect("tempdir");
        package(
            dir.path(),
            MANIFEST,
            &[
                (
                    "client.js",
                    "import { panel } from \"./lib/panel.js\";\nexport default (ctx) => panel(ctx);",
                ),
                ("lib/panel.js", "export function panel() {}"),
            ],
        );
        let half = discover_client_half(&spec(dir.path())).expect("half");
        assert_eq!(half.bundle, BundleMode::Assets);
    }

    #[test]
    fn the_manifest_can_override_the_mode() {
        let dir = tempfile::tempdir().expect("tempdir");
        package(
            dir.path(),
            r#"{"name":"demo","dsh":{"client":{"platform":"web","entry":"client.js","bundle":"inline"}}}"#,
            &[("client.js", "import \"./lib.js\";")],
        );
        let half = discover_client_half(&spec(dir.path())).expect("half");
        assert_eq!(half.bundle, BundleMode::Inline);
    }

    #[test]
    fn assets_resolve_inside_the_package_only() {
        let dir = tempfile::tempdir().expect("tempdir");
        package(
            dir.path(),
            MANIFEST,
            &[
                ("client.js", "export default 1;"),
                ("lib/panel.js", "export const x = 1;"),
            ],
        );
        let half = discover_client_half(&spec(dir.path())).expect("half");
        let resolved = resolve_asset(&half, "lib/panel.js").expect("asset");
        assert!(resolved.ends_with("lib/panel.js"));
        assert!(resolve_asset(&half, "../escape.js").is_err());
        assert!(resolve_asset(&half, "/etc/passwd").is_err());
        assert!(resolve_asset(&half, "missing.js").is_err());
    }
    #[cfg(unix)]
    #[test]
    fn asset_symlink_escape_is_rejected() {
        use std::os::unix::fs::symlink;

        let dir = tempfile::tempdir().expect("tempdir");
        let outside = tempfile::tempdir().expect("outside");
        std::fs::write(outside.path().join("secret.txt"), "secret").expect("secret");
        package(dir.path(), MANIFEST, &[("client.js", "export default 1;")]);
        symlink(
            outside.path().join("secret.txt"),
            dir.path().join("leak.js"),
        )
        .expect("symlink");
        let half = discover_client_half(&spec(dir.path())).expect("half");
        assert!(
            resolve_asset(&half, "leak.js").is_err(),
            "a symlink that resolves outside the package must be rejected"
        );
    }
}

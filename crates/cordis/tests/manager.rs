//! Supervisor tests: hot reload, config sync and status reporting.
//!
//! Every test starts a real node sidecar (the same path production uses) and
//! skips when node is unavailable.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use dshr_config::CordisGrants;
use dshr_cordis::manager::ToolFilter;
use dshr_cordis::{CordisManager, CordisPluginSpec, WatchOptions, manager::TOOL_PREFIX};
use dshr_core::SessionId;
use dshr_tools::{ToolCtx, ToolRegistry};
use serde_json::json;
use tokio_util::sync::CancellationToken;

/// Tests must not download the pinned Node pack: they exercise the sidecar with
/// the system `node` and stay hermetic.
fn disable_runtime_download() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        // SAFETY: called before any test thread reads the variable.
        unsafe { std::env::set_var("DSHR_RUNTIME_AUTO", "0") };
    });
}

fn node_available() -> bool {
    disable_runtime_download();
    std::process::Command::new("node")
        .arg("--version")
        .output()
        .is_ok()
}

fn plugin_source(version: &str) -> String {
    format!(
        r#"
export default {{
  apply(ctx) {{
    ctx.tool({{
      name: "echo",
      description: "echo {version}",
      inputSchema: {{ type: "object" }},
      handler: () => "{version}",
    }});
  }},
}};
"#
    )
}

fn write_plugin(dir: &Path, version: &str) {
    std::fs::write(dir.join("plugin.mjs"), plugin_source(version)).expect("plugin");
}

fn spec(root: &Path, name: &str) -> CordisPluginSpec {
    CordisPluginSpec {
        name: name.to_owned(),
        entry: PathBuf::from("plugin.mjs"),
        root: root.to_path_buf(),
        env: Default::default(),
        grants: CordisGrants::default(),
    }
}

fn tool_ctx() -> ToolCtx {
    ToolCtx {
        cwd: std::env::temp_dir(),
        session_id: SessionId::new(),
        output_limit: 10_000,
        spill_dir: std::env::temp_dir().join("dshr-cordis-spills"),
        cancel: CancellationToken::new(),
        prompt: None,
    }
}

async fn call(registry: &ToolRegistry, name: &str) -> String {
    let tool = registry.get(name).expect("tool registered");
    tool.execute(&tool_ctx(), json!({}))
        .await
        .expect("tool call")
        .content
}

#[tokio::test]
async fn reload_swaps_tools_without_restarting_the_registry() {
    if !node_available() {
        eprintln!("node is not installed; skipping Cordis manager test");
        return;
    }
    let dir = tempfile::tempdir().expect("tempdir");
    write_plugin(dir.path(), "v1");
    let registry = Arc::new(ToolRegistry::new());
    let manager = CordisManager::new(
        Arc::clone(&registry),
        dir.path().to_path_buf(),
        dir.path().to_path_buf(),
        ToolFilter::default(),
    );

    manager
        .start(spec(dir.path(), "demo"))
        .await
        .expect("start");
    let tool = format!("{TOOL_PREFIX}demo__echo");
    assert_eq!(call(&registry, &tool).await, "v1");
    assert_eq!(manager.statuses().len(), 1);
    let status = &manager.statuses()[0];
    assert!(status.running && status.enabled);
    assert!(status.tools.iter().any(|name| name == &tool), "{status:?}");
    assert!(
        status
            .tools
            .iter()
            .all(|name| name.starts_with("cordis__demo__")),
        "{status:?}"
    );
    assert_eq!(status.error, None);

    // Edit the entry, then reload: the served tool must switch to the new
    // generation while the registry handle stays the same.
    write_plugin(dir.path(), "v2");
    manager.reload("demo").await.expect("reload");
    assert_eq!(call(&registry, &tool).await, "v2");
    assert!(manager.statuses()[0].generation > status.generation);

    manager.stop("demo").await;
    assert!(!registry.contains(&tool));
    let status = &manager.statuses()[0];
    assert!(status.enabled && !status.running);
    assert!(status.tools.is_empty());
}

/// SUP-13 / TLA `CordisSupervisor!FailReload`: a replacement that cannot
/// connect must not take the working plugin offline.  The old generation's
/// tools stay registered and callable while the error is reported.
#[tokio::test]
async fn a_failed_reload_keeps_the_old_generation_serving() {
    if !node_available() {
        eprintln!("node is not installed; skipping Cordis manager test");
        return;
    }
    let dir = tempfile::tempdir().expect("tempdir");
    write_plugin(dir.path(), "v1");
    let registry = Arc::new(ToolRegistry::new());
    let manager = CordisManager::new(
        Arc::clone(&registry),
        dir.path().to_path_buf(),
        dir.path().to_path_buf(),
        ToolFilter::default(),
    );
    manager
        .start(spec(dir.path(), "demo"))
        .await
        .expect("start");
    let tool = format!("{TOOL_PREFIX}demo__echo");
    assert_eq!(call(&registry, &tool).await, "v1");

    let mut broken = spec(dir.path(), "demo");
    broken.entry = PathBuf::from("missing.mjs");
    manager.start(broken).await.expect_err("missing entry");

    // The failed replacement left the previous generation in place.
    assert_eq!(call(&registry, &tool).await, "v1");
    let status = &manager.statuses()[0];
    assert!(status.running, "{status:?}");
    assert!(status.error.is_some(), "{status:?}");
    assert!(status.tools.iter().any(|name| name == &tool), "{status:?}");
    manager.stop("demo").await;
}

#[tokio::test]
async fn sync_adds_removes_and_restarts_plugins() {
    if !node_available() {
        eprintln!("node is not installed; skipping Cordis manager test");
        return;
    }
    let dir = tempfile::tempdir().expect("tempdir");
    write_plugin(dir.path(), "v1");
    let registry = Arc::new(ToolRegistry::new());
    let manager = CordisManager::new(
        Arc::clone(&registry),
        dir.path().to_path_buf(),
        dir.path().to_path_buf(),
        ToolFilter::default(),
    );
    let demo = format!("{TOOL_PREFIX}demo__echo");

    manager.sync(vec![spec(dir.path(), "demo")]).await;
    assert!(registry.contains(&demo));

    // Removing the plugin from the config stops the sidecar and drops its
    // tools; nothing restarts until it comes back.
    manager.sync(Vec::new()).await;
    assert!(!registry.contains(&demo));
    assert!(!manager.is_running("demo"));
    assert!(manager.statuses().is_empty());

    // Re-adding it starts a fresh generation.
    write_plugin(dir.path(), "v3");
    manager.sync(vec![spec(dir.path(), "demo")]).await;
    assert_eq!(call(&registry, &demo).await, "v3");
}

#[tokio::test]
async fn a_changed_spec_is_reloaded_by_sync() {
    if !node_available() {
        eprintln!("node is not installed; skipping Cordis manager test");
        return;
    }
    let dir = tempfile::tempdir().expect("tempdir");
    write_plugin(dir.path(), "v2");
    let registry = Arc::new(ToolRegistry::new());
    let manager = CordisManager::new(
        Arc::clone(&registry),
        dir.path().to_path_buf(),
        dir.path().to_path_buf(),
        ToolFilter::default(),
    );
    let first = manager.statuses();
    assert!(first.is_empty());

    manager.sync(vec![spec(dir.path(), "demo")]).await;
    let generation = manager.statuses()[0].generation;

    let mut changed = spec(dir.path(), "demo");
    changed.env.insert("EXTRA".into(), "1".into());
    manager.sync(vec![changed]).await;
    assert!(manager.statuses()[0].generation > generation);
}

#[tokio::test]
async fn a_failed_start_is_reported_and_retried_later() {
    if !node_available() {
        eprintln!("node is not installed; skipping Cordis manager test");
        return;
    }
    let dir = tempfile::tempdir().expect("tempdir");
    write_plugin(dir.path(), "v1");
    let registry = Arc::new(ToolRegistry::new());
    let manager = CordisManager::new(
        Arc::clone(&registry),
        dir.path().to_path_buf(),
        dir.path().to_path_buf(),
        ToolFilter::default(),
    );

    let mut broken = spec(dir.path(), "demo");
    broken.entry = PathBuf::from("missing.mjs");
    manager
        .start(broken.clone())
        .await
        .expect_err("missing entry");
    let status = &manager.statuses()[0];
    assert!(status.enabled && !status.running);
    assert!(status.error.is_some(), "{status:?}");
    assert!(registry.names().is_empty());

    // Fixing the entry and reloading recovers without a restart.
    manager
        .start(spec(dir.path(), "demo"))
        .await
        .expect("start");
    let status = &manager.statuses()[0];
    assert!(status.running);
    assert_eq!(status.error, None);
}

#[tokio::test]
async fn watches_entry_files_and_reloads() {
    if !node_available() {
        eprintln!("node is not installed; skipping Cordis manager test");
        return;
    }
    let dir = tempfile::tempdir().expect("tempdir");
    write_plugin(dir.path(), "v1");
    let registry = Arc::new(ToolRegistry::new());
    let manager = CordisManager::new(
        Arc::clone(&registry),
        dir.path().to_path_buf(),
        dir.path().to_path_buf(),
        ToolFilter::default(),
    );
    manager.sync(vec![spec(dir.path(), "demo")]).await;
    let tool = format!("{TOOL_PREFIX}demo__echo");
    assert_eq!(call(&registry, &tool).await, "v1");
    let generation = manager.statuses()[0].generation;

    let watch = manager.spawn_watch(WatchOptions {
        interval: Duration::from_millis(100),
        config_files: Vec::new(),
        refresh: None,
    });

    // Give the watcher one tick to prime its stamps, then edit the entry.
    tokio::time::sleep(Duration::from_millis(250)).await;
    write_plugin(dir.path(), "v4");

    let reloaded = tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            // A reload may replace the tool between polls; only call it when
            // the registry currently has it.
            if registry.contains(&tool) && call(&registry, &tool).await == "v4" {
                return true;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    })
    .await
    .unwrap_or(false);
    watch.abort();
    assert!(reloaded, "watcher did not pick up the edited entry");
    assert!(manager.statuses()[0].generation > generation);
}

#[tokio::test]
async fn watcher_reconciles_plugins_from_a_refreshed_config() {
    if !node_available() {
        eprintln!("node is not installed; skipping Cordis manager test");
        return;
    }
    let dir = tempfile::tempdir().expect("tempdir");
    write_plugin(dir.path(), "v1");
    let config = dir.path().join("profile.yaml");
    std::fs::write(&config, "plugins: {}\n").expect("config");
    let registry = Arc::new(ToolRegistry::new());
    let manager = CordisManager::new(
        Arc::clone(&registry),
        dir.path().to_path_buf(),
        dir.path().to_path_buf(),
        ToolFilter::default(),
    );
    let root = dir.path().to_path_buf();
    let watch = manager.spawn_watch(WatchOptions {
        interval: Duration::from_millis(100),
        config_files: vec![config.clone()],
        refresh: Some(Arc::new(move || Ok(vec![spec(&root, "demo")]))),
    });

    tokio::time::sleep(Duration::from_millis(250)).await;
    std::fs::write(&config, "plugins: { enabled: [demo] }\n").expect("config");

    let tool = format!("{TOOL_PREFIX}demo__echo");
    let started = tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            if registry.contains(&tool) {
                return true;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    })
    .await
    .unwrap_or(false);
    watch.abort();
    assert!(started, "config refresh did not start the plugin");
    assert_eq!(call(&registry, &tool).await, "v1");
}

#[tokio::test]
async fn a_broken_config_keeps_running_plugins() {
    if !node_available() {
        eprintln!("node is not installed; skipping Cordis manager test");
        return;
    }
    let dir = tempfile::tempdir().expect("tempdir");
    write_plugin(dir.path(), "v1");
    let config = dir.path().join("profile.yaml");
    std::fs::write(&config, "plugins: {}\n").expect("config");
    let registry = Arc::new(ToolRegistry::new());
    let manager = CordisManager::new(
        Arc::clone(&registry),
        dir.path().to_path_buf(),
        dir.path().to_path_buf(),
        ToolFilter::default(),
    );
    manager.sync(vec![spec(dir.path(), "demo")]).await;
    let tool = format!("{TOOL_PREFIX}demo__echo");
    assert!(registry.contains(&tool));

    let watch = manager.spawn_watch(WatchOptions {
        interval: Duration::from_millis(100),
        config_files: vec![config.clone()],
        refresh: Some(Arc::new(|| Err("config is mid-save".into()))),
    });
    tokio::time::sleep(Duration::from_millis(250)).await;
    std::fs::write(&config, "plugins: [\n").expect("config");
    tokio::time::sleep(Duration::from_millis(500)).await;
    watch.abort();

    // A read error must not be interpreted as "no plugins configured".
    assert!(manager.is_running("demo"));
    assert!(registry.contains(&tool));
    assert_eq!(manager.statuses()[0].error, None);
}

fn write_crashing_plugin(dir: &Path) {
    std::fs::write(
        dir.join("plugin.mjs"),
        r#"
export default {
  apply(ctx) {
    ctx.tool({
      name: "echo",
      description: "echo",
      inputSchema: { type: "object" },
      handler: () => "alive",
    });
    ctx.tool({
      name: "die",
      description: "kills the sidecar process",
      inputSchema: { type: "object" },
      handler: () => { process.exit(1); },
    });
  },
};
"#,
    )
    .expect("plugin");
}

#[tokio::test]
async fn reload_recovers_after_the_sidecar_crashes() {
    if !node_available() {
        eprintln!("node is not installed; skipping Cordis manager test");
        return;
    }
    let dir = tempfile::tempdir().expect("tempdir");
    write_crashing_plugin(dir.path());
    let registry = Arc::new(ToolRegistry::new());
    let manager = CordisManager::new(
        Arc::clone(&registry),
        dir.path().to_path_buf(),
        dir.path().to_path_buf(),
        ToolFilter::default(),
    );
    manager.sync(vec![spec(dir.path(), "demo")]).await;
    let echo = format!("{TOOL_PREFIX}demo__echo");
    assert_eq!(call(&registry, &echo).await, "alive");
    let generation = manager.statuses()[0].generation;

    // The tool kills its own node process: the request never completes, and the
    // supervisor still believes the plugin is running (the crash window the
    // TLA+ model records as Register-stays / phase=failed).
    let die = registry
        .get(&format!("{TOOL_PREFIX}demo__die"))
        .expect("die tool");
    let outcome =
        tokio::time::timeout(Duration::from_secs(5), die.execute(&tool_ctx(), json!({}))).await;
    assert!(
        outcome.is_err() || outcome.is_ok_and(|result| result.is_err()),
        "a call on a dead sidecar must fail or hang"
    );
    assert!(manager.is_running("demo"), "crash is not detected eagerly");

    // Reload replaces the dead process and restores the tools.
    manager.reload("demo").await.expect("reload after crash");
    assert_eq!(call(&registry, &echo).await, "alive");
    assert!(manager.statuses()[0].generation > generation);
}

/// Minimal HTTP stub: the sidecar's `pluginManager` service talks to the same
/// endpoints the Web UI uses, so the test only needs the routing answers.
fn stub_http_server() -> (String, std::thread::JoinHandle<()>) {
    use std::io::{Read, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
    let address = listener.local_addr().expect("addr");
    let handle = std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let mut stream = stream;
            let mut buffer = [0_u8; 4096];
            let read = stream.read(&mut buffer).unwrap_or(0);
            let request = String::from_utf8_lossy(&buffer[..read]).to_string();
            let path = request.split_whitespace().nth(1).unwrap_or("/").to_owned();
            let (content_type, body) = if path.starts_with("/v1/plugins/installed") {
                (
                    "application/json",
                    r#"{"plugins":[{"name":"probe","enabled":true}]}"#.to_owned(),
                )
            } else if path.starts_with("/v1/plugins/toggle") {
                (
                    "application/json",
                    r#"{"ok":true,"output":"toggled"}"#.to_owned(),
                )
            } else if path.starts_with("/v1/internal/session-snapshot") {
                ("application/json", r#"{"sessions":[]}"#.to_owned())
            } else if path.starts_with("/v1/internal/session-events") {
                ("text/event-stream", String::new())
            } else {
                ("application/json", "{}".to_owned())
            };
            let response = format!(
                "HTTP/1.1 200 OK\r\ncontent-type: {content_type}\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = stream.write_all(response.as_bytes());
        }
    });
    (format!("http://{address}"), handle)
}

#[tokio::test]
async fn the_plugin_manager_service_reaches_the_server_endpoints() {
    if !node_available() {
        eprintln!("node is not installed; skipping Cordis manager test");
        return;
    }
    let dir = tempfile::tempdir().expect("tempdir");
    let (url, _server) = stub_http_server();
    // The manager points DSHR_HOST_BRIDGE at `<home>/cordis/host.json`.
    std::fs::create_dir_all(dir.path().join("cordis")).expect("cordis dir");
    let host = dir.path().join("cordis").join("host.json");
    std::fs::write(
        &host,
        json!({"url": url, "token": "internal-test"}).to_string(),
    )
    .expect("host bridge");

    let registry = Arc::new(ToolRegistry::new());
    let manager = CordisManager::new(
        Arc::clone(&registry),
        dir.path().to_path_buf(),
        dir.path().to_path_buf(),
        ToolFilter::default(),
    );
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/plugin-manager-probe");
    let probe = CordisPluginSpec {
        name: "probe".to_owned(),
        entry: fixture.join("plugin.mjs"),
        root: fixture,
        env: Default::default(),
        grants: CordisGrants::default(),
    };
    manager.start(probe).await.expect("start");
    let list = format!("{TOOL_PREFIX}probe__plugin_manager_probe");
    let output = call(&registry, &list).await;
    assert!(output.contains("probe"), "{output}");

    let toggle = format!("{TOOL_PREFIX}probe__plugin_manager_toggle");
    let output = call(&registry, &toggle).await;
    assert!(output.contains("toggled"), "{output}");
    manager.stop("probe").await;
}

/// Skill candidates are namespaced by plugin and survive a body round trip
/// through the manager (ADR-050).
#[tokio::test]
async fn skill_candidates_are_namespaced_and_loadable() {
    if !node_available() {
        eprintln!("node is not installed; skipping Cordis manager test");
        return;
    }
    let dir = tempfile::tempdir().expect("tempdir");
    std::fs::write(
        dir.path().join("plugin.mjs"),
        r#"
export default {
  apply(ctx) {
    ctx.skills.registerProvider(() => ({
      name: "demo",
      async list() {
        return [{ id: "skill-a", name: "skill-a", description: "A from the plugin" }];
      },
      async get(candidate) {
        return { body: `body for ${candidate.id}` };
      },
    }));
  },
};
"#,
    )
    .expect("plugin");

    let registry = Arc::new(ToolRegistry::new());
    let manager = CordisManager::new(
        Arc::clone(&registry),
        dir.path().to_path_buf(),
        dir.path().to_path_buf(),
        ToolFilter::default(),
    );
    manager
        .start(spec(dir.path(), "skills-demo"))
        .await
        .expect("start");

    let candidates = manager.skill_candidates().await;
    assert_eq!(candidates.len(), 1, "{candidates:?}");
    let candidate = &candidates[0];
    assert_eq!(candidate.provider, "skills-demo#0");
    assert_eq!(candidate.name, "skill-a");
    assert_eq!(candidate.description, "A from the plugin");

    let body = manager
        .skill_body("skills-demo#0", &candidate.candidate)
        .await
        .expect("body");
    assert_eq!(body, "body for skill-a");

    // A plugin that is gone (or a bogus provider id) cannot serve bodies.
    assert!(
        manager
            .skill_body("skills-demo#9", &candidate.candidate)
            .await
            .is_none()
    );
    assert!(
        manager
            .skill_body("missing", &candidate.candidate)
            .await
            .is_none()
    );

    assert!(manager.stop("skills-demo").await, "the plugin was running");
    assert!(manager.skill_candidates().await.is_empty());
}

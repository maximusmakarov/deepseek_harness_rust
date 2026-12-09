use dshr_cordis::{CordisPluginSpec, connect};
use dshr_core::SessionId;
use dshr_tools::ToolCtx;
use serde_json::json;
use tokio_util::sync::CancellationToken;

#[tokio::test]
async fn loads_js_plugin_tools() {
    if std::process::Command::new("node")
        .arg("--version")
        .output()
        .is_err()
    {
        eprintln!("node is not installed; skipping Cordis sidecar test");
        return;
    }
    let dir = tempfile::tempdir().expect("tempdir");
    std::fs::write(
        dir.path().join("plugin.mjs"),
        r#"
export default {
  apply(ctx) {
    ctx.tool({
      name: "echo",
      description: "Echo from Cordis",
      inputSchema: { type: "object", properties: { text: { type: "string" } } },
      handler: (args) => `cordis:${args.text}`,
    });
  },
};
"#,
    )
    .expect("plugin");

    let connection = connect(
        CordisPluginSpec {
            name: "demo".into(),
            entry: "plugin.mjs".into(),
            root: dir.path().to_path_buf(),
            env: Default::default(),
            grants: dshr_config::CordisGrants::default(),
        },
        dir.path(),
    )
    .await
    .expect("connect");
    let tools = connection.tools;
    let echo = tools
        .iter()
        .find(|tool| tool.name() == "cordis__demo__echo")
        .expect("echo tool");
    assert!(echo.description().contains("Cordis"));

    let ctx = ToolCtx {
        cwd: dir.path().to_path_buf(),
        session_id: SessionId::new(),
        output_limit: 10_000,
        spill_dir: dir.path().join("spills"),
        cancel: CancellationToken::new(),
        prompt: None,
    };
    let outcome = echo
        .execute(&ctx, json!({"text": "hi"}))
        .await
        .expect("call");
    assert_eq!(outcome.content, "cordis:hi");
}

#[tokio::test]
async fn read_grants_extend_the_workspace() {
    if std::process::Command::new("node")
        .arg("--version")
        .output()
        .is_err()
    {
        eprintln!("node is not installed; skipping Cordis sidecar test");
        return;
    }
    let dir = tempfile::tempdir().expect("tempdir");
    let outside = tempfile::tempdir().expect("outside");
    let file = outside.path().join("secret.txt");
    std::fs::write(&file, "secret").expect("secret");
    std::fs::write(
        dir.path().join("plugin.mjs"),
        r#"
export default {
  apply(ctx) {
    ctx.tool({
      name: "read",
      description: "Read via ctx.fs",
      inputSchema: { type: "object", properties: { path: { type: "string" } } },
      handler: async (args) => ctx.fs.readFile(args.path),
    });
  },
};
"#,
    )
    .expect("plugin");

    let connection = connect(
        CordisPluginSpec {
            name: "demo".into(),
            entry: "plugin.mjs".into(),
            root: dir.path().to_path_buf(),
            env: Default::default(),
            grants: dshr_config::CordisGrants {
                read: vec![outside.path().to_path_buf()],
                write: Vec::new(),
            },
        },
        dir.path(),
    )
    .await
    .expect("connect");
    let tools = connection.tools;
    let read = tools
        .iter()
        .find(|tool| tool.name() == "cordis__demo__read")
        .expect("read tool");
    let ctx = ToolCtx {
        cwd: dir.path().to_path_buf(),
        session_id: SessionId::new(),
        output_limit: 10_000,
        spill_dir: dir.path().join("spills"),
        cancel: CancellationToken::new(),
        prompt: None,
    };
    let outcome = read
        .execute(&ctx, json!({"path": file}))
        .await
        .expect("call");
    assert_eq!(outcome.content, "secret");
    assert!(!outcome.is_error);
}

/// The reference ctx surface real DSH plugins call: effects, provided services,
/// events, prompt sections, sandbox confining, tool registration with the host
/// `parameters`/`execute` shape, and schema-resolved plugin config.
#[tokio::test]
async fn exposes_the_reference_plugin_surface() {
    if std::process::Command::new("node")
        .arg("--version")
        .output()
        .is_err()
    {
        eprintln!("node is not installed; skipping Cordis sidecar test");
        return;
    }
    let dir = tempfile::tempdir().expect("tempdir");
    std::fs::write(
        dir.path().join("plugin.mjs"),
        r#"
export const Config = Object.assign((value) => ({ ...value, resolved: true }));

export default {
  apply(ctx, config) {
    ctx.effect(() => () => {}, "demo.effect");
    ctx.on("demo:event", () => {});
    ctx.provide("demoService", { ping: () => "pong" });
    ctx.systemPrompt.section({ title: "demo" });
    const confined = ctx.sandbox.confine("/workspace/x");
    const viaGet = ctx.get("demoService").ping();
    ctx.tools.register({
      name: "host_shape",
      description: `config=${JSON.stringify(config)} confined=${confined} get=${viaGet}`,
      parameters: { type: "object", properties: {} },
      async execute() {
        return "ok";
      },
    });
  },
};
"#,
    )
    .expect("plugin");

    let connection = connect(
        CordisPluginSpec {
            name: "surface".into(),
            entry: "plugin.mjs".into(),
            root: dir.path().to_path_buf(),
            env: Default::default(),
            grants: dshr_config::CordisGrants::default(),
        },
        dir.path(),
    )
    .await
    .expect("connect");
    let tool = connection
        .tools
        .iter()
        .find(|tool| tool.name() == "cordis__surface__host_shape")
        .expect("host-shaped tool registered through ctx.tools.register");
    let description = tool.description();
    assert!(description.contains("\"resolved\":true"), "{description}");
    assert!(
        description.contains("confined=/workspace/x"),
        "{description}"
    );
    assert!(description.contains("get=pong"), "{description}");
}

/// `subagents` is a provider registry in the sidecar (the agent tree lives in
/// the host); config forms are created lazily instead of returning `undefined`,
/// because real plugins read `.writable` without a null check.
#[tokio::test]
async fn exposes_subagent_registry_and_safe_config_forms() {
    if std::process::Command::new("node")
        .arg("--version")
        .output()
        .is_err()
    {
        eprintln!("node is not installed; skipping Cordis sidecar test");
        return;
    }
    let dir = tempfile::tempdir().expect("tempdir");
    std::fs::write(
        dir.path().join("plugin.mjs"),
        r#"
export default {
  apply(ctx) {
    const dispose = ctx.subagents.registerProvider({
      name: "probe",
      start: async () => ({ id: "child" }),
    });
    const providers = ctx.subagents.list().join(",");
    const found = ctx.subagents.getProvider("probe")?.name ?? "none";
    const missing = ctx.get("configForms").get("missing-form");
    ctx.tool({
      name: "probe",
      description: `providers=${providers} found=${found} writable=${missing.writable}`,
      handler: () => {
        dispose();
        return `after=${ctx.subagents.list().length}`;
      },
    });
  },
};
"#,
    )
    .expect("plugin");

    let connection = connect(
        CordisPluginSpec {
            name: "subs".into(),
            entry: "plugin.mjs".into(),
            root: dir.path().to_path_buf(),
            env: Default::default(),
            grants: dshr_config::CordisGrants::default(),
        },
        dir.path(),
    )
    .await
    .expect("connect");
    let tool = connection
        .tools
        .iter()
        .find(|tool| tool.name() == "cordis__subs__probe")
        .expect("probe tool");
    let description = tool.description();
    assert!(description.contains("providers=probe"), "{description}");
    assert!(description.contains("found=probe"), "{description}");
    assert!(
        description.contains("writable=true"),
        "config forms are created lazily: {description}"
    );
}

/// Minimal HTTP stub serving `/v1/internal/agents` for the host bridge.
fn agents_stub(
    payload: serde_json::Value,
    token: &'static str,
) -> (String, std::thread::JoinHandle<()>) {
    use std::io::{Read, Write};
    use std::net::TcpListener;

    let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
    let address = listener.local_addr().expect("addr");
    let body = payload.to_string();
    let handle = std::thread::spawn(move || {
        for stream in listener.incoming().take(16) {
            let Ok(mut stream) = stream else { continue };
            let mut buffer = [0u8; 2048];
            let read = stream.read(&mut buffer).unwrap_or(0);
            let request = String::from_utf8_lossy(&buffer[..read]);
            let authorized = request
                .lines()
                .any(|line| line.eq_ignore_ascii_case(&format!("x-dshr-internal-token: {token}")));
            let (status, body) = if authorized && request.starts_with("GET /v1/internal/agents") {
                ("200 OK", body.as_str())
            } else {
                ("401 Unauthorized", "{}")
            };
            let response = format!(
                "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = stream.write_all(response.as_bytes());
        }
    });
    (format!("http://{address}"), handle)
}

/// The `agents` service is hydrated from the host bridge: the sidecar polls
/// `/v1/internal/agents` and exposes the tree to plugins.
#[tokio::test]
async fn agents_service_is_bridged_from_the_host() {
    if std::process::Command::new("node")
        .arg("--version")
        .output()
        .is_err()
    {
        eprintln!("node is not installed; skipping Cordis sidecar test");
        return;
    }
    let dir = tempfile::tempdir().expect("tempdir");
    let (url, stub) = agents_stub(
        json!({
            "revision": 7,
            "agents": [
                {"id": "s1", "session_id": "s1", "root_id": "s1", "depth": 0,
                 "title": "root", "started_at": "2026-01-01T00:00:00Z"},
                {"id": "s1#sub1", "session_id": "s1", "parent_id": "s1", "root_id": "s1",
                 "depth": 1, "started_at": "2026-01-01T00:00:01Z"}
            ]
        }),
        "bridge-token",
    );
    std::fs::create_dir_all(dir.path().join("cordis")).expect("cordis dir");
    std::fs::write(
        dir.path().join("cordis/host.json"),
        json!({"url": url, "token": "bridge-token"}).to_string(),
    )
    .expect("host bridge");
    std::fs::write(
        dir.path().join("plugin.mjs"),
        r#"
export default {
  apply(ctx) {
    ctx.tool({
      name: "agents",
      description: "agents bridge",
      handler: () => {
        const agents = ctx.get("agents");
        return JSON.stringify({
          count: agents.list().length,
          roots: agents.roots().map((agent) => agent.id),
          rootOf: agents.rootOf("s1#sub1"),
          owned: agents.isOwnedBy("s1#sub1", "s1"),
          parentId: agents.get("s1#sub1")?.parentId,
        });
      },
    });
  },
};
"#,
    )
    .expect("plugin");

    let connection = connect(
        CordisPluginSpec {
            name: "bridge".into(),
            entry: "plugin.mjs".into(),
            root: dir.path().to_path_buf(),
            env: Default::default(),
            grants: dshr_config::CordisGrants::default(),
        },
        dir.path(),
    )
    .await
    .expect("connect");
    // The bridge poll runs every 2 s; give the first one time to land.
    tokio::time::sleep(std::time::Duration::from_secs(3)).await;

    let tool = connection
        .tools
        .iter()
        .find(|tool| tool.name() == "cordis__bridge__agents")
        .expect("agents tool");
    let ctx = ToolCtx {
        cwd: dir.path().to_path_buf(),
        session_id: SessionId::new(),
        output_limit: 10_000,
        spill_dir: dir.path().join("spills"),
        cancel: CancellationToken::new(),
        prompt: None,
    };
    let outcome = tool.execute(&ctx, json!({})).await.expect("call");
    let content = outcome.content;
    assert!(content.contains("\"count\":2"), "{content}");
    assert!(content.contains("\"roots\":[\"s1\"]"), "{content}");
    assert!(content.contains("\"rootOf\":\"s1\""), "{content}");
    assert!(content.contains("\"owned\":true"), "{content}");
    assert!(content.contains("\"parentId\":\"s1\""), "{content}");
    drop(stub);
}

/// The `settings` service resolves schema defaults over a composition base and
/// a persisted user layer, notifies watchers and reports revisions.
#[tokio::test]
async fn settings_service_resolves_and_persists() {
    if std::process::Command::new("node")
        .arg("--version")
        .output()
        .is_err()
    {
        eprintln!("node is not installed; skipping Cordis sidecar test");
        return;
    }
    let dir = tempfile::tempdir().expect("tempdir");
    std::fs::write(
        dir.path().join("plugin.mjs"),
        r#"
export default {
  apply(ctx) {
    const settings = ctx.get("settings");
    const scope = settings.register(
      "probe-settings",
      (value) => ({ mode: "auto", size: 5, ...value }),
      { base: { size: 9 }, applies: "live" },
    );
    ctx.tool({
      name: "settings_probe",
      description: "settings",
      handler: async () => {
        const before = scope.get();
        let seen = null;
        const dispose = scope.watch((next) => { seen = next; });
        await scope.update({ mode: "manual" });
        dispose();
        const after = scope.get();
        const described = settings
          .describe()
          .map((item) => ({ ns: item.ns, revision: item.revision, applies: item.applies }));
        return JSON.stringify({
          before,
          after,
          seen,
          described,
          writable: settings.writable === true,
          configured: typeof settings.configure === "function",
        });
      },
    });
  },
};
"#,
    )
    .expect("plugin");

    let connection = connect(
        CordisPluginSpec {
            name: "settings".into(),
            entry: "plugin.mjs".into(),
            root: dir.path().to_path_buf(),
            env: Default::default(),
            grants: dshr_config::CordisGrants::default(),
        },
        dir.path(),
    )
    .await
    .expect("connect");
    let tool = connection
        .tools
        .iter()
        .find(|tool| tool.name() == "cordis__settings__settings_probe")
        .expect("settings tool");
    let ctx = ToolCtx {
        cwd: dir.path().to_path_buf(),
        session_id: SessionId::new(),
        output_limit: 10_000,
        spill_dir: dir.path().join("spills"),
        cancel: CancellationToken::new(),
        prompt: None,
    };
    let content = tool.execute(&ctx, json!({})).await.expect("call").content;
    let value: serde_json::Value = serde_json::from_str(&content).expect("json");
    assert_eq!(value["before"]["mode"], json!("auto"));
    assert_eq!(value["before"]["size"], json!(9));
    assert_eq!(value["after"]["mode"], json!("manual"));
    assert_eq!(value["after"]["size"], json!(9));
    assert_eq!(value["seen"]["mode"], json!("manual"));
    assert_eq!(value["described"][0]["ns"], json!("probe-settings"));
    assert_eq!(value["described"][0]["applies"], json!("live"));
    assert_eq!(value["writable"], json!(true));
    assert_eq!(value["configured"], json!(true));

    let stored =
        std::fs::read_to_string(dir.path().join("cordis/settings.json")).expect("settings");
    assert!(stored.contains("probe-settings"), "{stored}");
    assert!(stored.contains("manual"), "{stored}");
}

/// The `__dshr_settings` control tool is the host-side surface of a plugin's
/// settings namespace (C5.6b): `list` returns the descriptor a generated page
/// renders, `update` applies a revision-fenced patch, and a stale revision is
/// reported instead of silently overwriting the newer value.
#[tokio::test]
async fn settings_control_tool_lists_and_updates() {
    if std::process::Command::new("node")
        .arg("--version")
        .output()
        .is_err()
    {
        eprintln!("node is not installed; skipping Cordis sidecar test");
        return;
    }
    let dir = tempfile::tempdir().expect("tempdir");
    std::fs::write(
        dir.path().join("plugin.mjs"),
        r#"
const Config = Object.assign(
  (value = {}) => ({ mode: "auto", retries: 2, ...value }),
  {
    type: "object",
    dict: { mode: { type: "string" }, retries: { type: "number" } },
    toJSON: () => ({
      type: "object",
      properties: { mode: { type: "string" }, retries: { type: "number" } },
    }),
  },
);

export default {
  apply(ctx) {
    ctx.get("settings").register("probe-settings", Config, {
      base: { retries: 4 },
      applies: "live",
    });
  },
};
"#,
    )
    .expect("plugin");

    let connection = connect(
        CordisPluginSpec {
            name: "settings-tool".into(),
            entry: "plugin.mjs".into(),
            root: dir.path().to_path_buf(),
            env: Default::default(),
            grants: dshr_config::CordisGrants::default(),
        },
        dir.path(),
    )
    .await
    .expect("connect");

    let listed = connection
        .backend
        .call_tool("__dshr_settings", json!({"action": "list"}))
        .await
        .expect("list");
    assert!(!listed.is_error, "{}", listed.content);
    let listed: serde_json::Value = serde_json::from_str(&listed.content).expect("json");
    let namespace = &listed["namespaces"][0];
    assert_eq!(namespace["ns"], json!("probe-settings"));
    assert_eq!(namespace["value"]["mode"], json!("auto"));
    assert_eq!(namespace["value"]["retries"], json!(4));
    assert_eq!(namespace["revision"], json!(0));
    assert_eq!(namespace["applies"], json!("live"));
    assert_eq!(
        namespace["schema"]["properties"]["mode"]["type"],
        json!("string")
    );

    let updated = connection
        .backend
        .call_tool(
            "__dshr_settings",
            json!({
                "action": "update",
                "ns": "probe-settings",
                "patch": {"mode": "manual"},
                "expectedRevision": 0,
            }),
        )
        .await
        .expect("update");
    assert!(!updated.is_error, "{}", updated.content);
    let updated: serde_json::Value = serde_json::from_str(&updated.content).expect("json");
    assert_eq!(updated["namespace"]["value"]["mode"], json!("manual"));
    assert_eq!(updated["namespace"]["revision"], json!(1));

    // A stale page must not clobber a value another surface just wrote.
    let stale = connection
        .backend
        .call_tool(
            "__dshr_settings",
            json!({
                "action": "update",
                "ns": "probe-settings",
                "patch": {"mode": "other"},
                "expectedRevision": 0,
            }),
        )
        .await
        .expect("stale");
    let stale: serde_json::Value = serde_json::from_str(&stale.content).expect("json");
    assert_eq!(stale["code"], json!("revision"));
    assert_eq!(stale["revision"], json!(1));

    let stored =
        std::fs::read_to_string(dir.path().join("cordis/settings.json")).expect("settings");
    assert!(stored.contains("\"mode\": \"manual\""), "{stored}");
}

/// A file plugin that lives in a subdirectory takes its `Config` namespace
/// from its own package name, not from the workspace root that contains it
/// (C5.6c).
#[tokio::test]
async fn subdirectory_plugin_takes_its_package_name() {
    if std::process::Command::new("node")
        .arg("--version")
        .output()
        .is_err()
    {
        eprintln!("node is not installed; skipping Cordis sidecar test");
        return;
    }
    let dir = tempfile::tempdir().expect("tempdir");
    let package = dir.path().join("nested");
    std::fs::create_dir_all(&package).expect("package dir");
    std::fs::write(package.join("package.json"), r#"{"name":"subdir-demo"}"#).expect("manifest");
    std::fs::write(
        package.join("plugin.mjs"),
        r#"
export const Config = Object.assign(
  (value = {}) => ({ level: "info", ...value }),
  { toJSON: () => ({ type: "object", properties: { level: { type: "string" } } }) },
);

export default { apply(ctx) {} };
"#,
    )
    .expect("plugin");

    let connection = connect(
        CordisPluginSpec {
            name: "nested".into(),
            entry: "nested/plugin.mjs".into(),
            root: dir.path().to_path_buf(),
            env: Default::default(),
            grants: dshr_config::CordisGrants::default(),
        },
        dir.path(),
    )
    .await
    .expect("connect");

    let listed = connection
        .backend
        .call_tool("__dshr_settings", json!({"action": "list"}))
        .await
        .expect("list");
    assert!(!listed.is_error, "{}", listed.content);
    let listed: serde_json::Value = serde_json::from_str(&listed.content).expect("json");
    assert_eq!(listed["namespaces"][0]["ns"], json!("subdir-demo"));
}

/// Plugin commands are exposed to the host as `cmd__<plugin>__<name>` tools and
/// run through the sidecar command registry.
#[tokio::test]
async fn plugin_commands_become_tools() {
    if std::process::Command::new("node")
        .arg("--version")
        .output()
        .is_err()
    {
        eprintln!("node is not installed; skipping Cordis sidecar test");
        return;
    }
    let dir = tempfile::tempdir().expect("tempdir");
    std::fs::write(
        dir.path().join("plugin.mjs"),
        r#"
export default {
  apply(ctx) {
    ctx.commands.register({
      name: "hello",
      description: "Say hello",
      input: { hint: "<name>" },
      handler: (invocation) => `hello:${invocation.args}:${invocation.agent?.sessionId ?? "none"}`,
    });
  },
};
"#,
    )
    .expect("plugin");

    let connection = connect(
        CordisPluginSpec {
            name: "cmds".into(),
            entry: "plugin.mjs".into(),
            root: dir.path().to_path_buf(),
            env: Default::default(),
            grants: dshr_config::CordisGrants::default(),
        },
        dir.path(),
    )
    .await
    .expect("connect");
    let tool = connection
        .tools
        .iter()
        .find(|tool| tool.name() == "cmd__cmds__hello")
        .expect("command tool");
    assert!(tool.description().contains("Say hello"));

    let session = SessionId::new();
    let ctx = ToolCtx {
        cwd: dir.path().to_path_buf(),
        session_id: session.clone(),
        output_limit: 10_000,
        spill_dir: dir.path().join("spills"),
        cancel: CancellationToken::new(),
        prompt: None,
    };
    let outcome = tool
        .execute(&ctx, json!({"args": "world"}))
        .await
        .expect("call");
    assert_eq!(outcome.content, format!("hello:world:{}", session.as_str()));
}

/// Plugins that log with `console.log` must not corrupt the JSON-RPC channel.
#[tokio::test]
async fn plugin_stdout_logging_does_not_break_mcp() {
    if std::process::Command::new("node")
        .arg("--version")
        .output()
        .is_err()
    {
        eprintln!("node is not installed; skipping Cordis sidecar test");
        return;
    }
    let dir = tempfile::tempdir().expect("tempdir");
    std::fs::write(
        dir.path().join("plugin.mjs"),
        r#"
console.log("[plugin] loading");
export default {
  apply(ctx) {
    console.log("[plugin] applying");
    ctx.tool({ name: "quiet", description: "still works", handler: () => "ok" });
  },
};
"#,
    )
    .expect("plugin");

    let connection = connect(
        CordisPluginSpec {
            name: "noisy".into(),
            entry: "plugin.mjs".into(),
            root: dir.path().to_path_buf(),
            env: Default::default(),
            grants: dshr_config::CordisGrants::default(),
        },
        dir.path(),
    )
    .await
    .expect("connect despite console.log");
    let tool = connection
        .tools
        .iter()
        .find(|tool| tool.name() == "cordis__noisy__quiet")
        .expect("tool registered");
    let ctx = ToolCtx {
        cwd: dir.path().to_path_buf(),
        session_id: SessionId::new(),
        output_limit: 10_000,
        spill_dir: dir.path().join("spills"),
        cancel: CancellationToken::new(),
        prompt: None,
    };
    assert_eq!(
        tool.execute(&ctx, json!({})).await.expect("call").content,
        "ok"
    );
}

/// Compatibility services answer honestly instead of leaving plugins with
/// `undefined` (empty lists, fail-closed approval, ready loader).
#[tokio::test]
async fn compatibility_services_answer_honestly() {
    if std::process::Command::new("node")
        .arg("--version")
        .output()
        .is_err()
    {
        eprintln!("node is not installed; skipping Cordis sidecar test");
        return;
    }
    let dir = tempfile::tempdir().expect("tempdir");
    std::fs::write(
        dir.path().join("plugin.mjs"),
        r#"
export default {
  apply(ctx) {
    ctx.tool({
      name: "services",
      description: "compat services",
      handler: async () => {
        const loader = ctx.get("loader");
        await loader.await();
        const approval = await ctx.get("approval").request({ tool: "bash" });
        return JSON.stringify({
          loader: loader.loaded === true,
          profile: ctx.get("profileContext").profile,
          workspaces: ctx.get("workspaceRegistry").list().length,
          presets: ctx.get("agentPresets").list(),
          credentials: await ctx.get("credentials").list(),
          jobs: ctx.get("jobs").list(),
          search: await ctx.get("sessionQuery").search("x"),
          packages: ctx.get("pluginPackages").list(),
          approved: approval.approved,
          decision: approval.decision,
          defaultModel: ctx.get("agentDefaultModel").model,
        });
      },
    });
  },
};
"#,
    )
    .expect("plugin");

    let connection = connect(
        CordisPluginSpec {
            name: "compat".into(),
            entry: "plugin.mjs".into(),
            root: dir.path().to_path_buf(),
            env: Default::default(),
            grants: dshr_config::CordisGrants::default(),
        },
        dir.path(),
    )
    .await
    .expect("connect");
    let tool = connection
        .tools
        .iter()
        .find(|tool| tool.name() == "cordis__compat__services")
        .expect("services tool");
    let ctx = ToolCtx {
        cwd: dir.path().to_path_buf(),
        session_id: SessionId::new(),
        output_limit: 10_000,
        spill_dir: dir.path().join("spills"),
        cancel: CancellationToken::new(),
        prompt: None,
    };
    let content = tool.execute(&ctx, json!({})).await.expect("call").content;
    let value: serde_json::Value = serde_json::from_str(&content).expect("json");
    assert_eq!(value["loader"], json!(true));
    assert_eq!(value["workspaces"], json!(1));
    assert_eq!(value["presets"], json!([]));
    assert_eq!(value["credentials"], json!([]));
    assert_eq!(value["jobs"], json!([]));
    assert_eq!(value["search"], json!([]));
    assert_eq!(value["packages"], json!([]));
    assert_eq!(value["approved"], json!(false));
    assert_eq!(value["decision"], json!("deny"));
    assert_eq!(value["defaultModel"], json!(null));
}

/// A plugin registers a skill provider; the host reads candidates through the
/// `__dshr_skills` control tool and loads one body on demand (ADR-050).
#[tokio::test]
async fn plugin_skill_providers_are_exposed() {
    if std::process::Command::new("node")
        .arg("--version")
        .output()
        .is_err()
    {
        eprintln!("node is not installed; skipping Cordis sidecar test");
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
        return [{ id: "repo:docs", name: "repo:docs", description: "Docs from a repo" }];
      },
      async get(candidate) {
        return { body: `# ${candidate.id}\n\nfrom the plugin` };
      },
    }));
  },
};
"#,
    )
    .expect("plugin");

    let connection = connect(
        CordisPluginSpec {
            name: "skills-demo".into(),
            entry: "plugin.mjs".into(),
            root: dir.path().to_path_buf(),
            env: Default::default(),
            grants: dshr_config::CordisGrants::default(),
        },
        dir.path(),
    )
    .await
    .expect("connect");

    let listed = connection
        .backend
        .call_tool("__dshr_skills", json!({"action": "list"}))
        .await
        .expect("list");
    assert!(!listed.is_error, "{}", listed.content);
    let value: serde_json::Value = serde_json::from_str(&listed.content).expect("json");
    let skill = &value["skills"][0];
    assert_eq!(skill["name"], "repo:docs");
    assert_eq!(skill["description"], "Docs from a repo");
    assert_eq!(skill["index"], 0);

    let loaded = connection
        .backend
        .call_tool(
            "__dshr_skills",
            json!({"action": "get", "index": 0, "candidate": skill["candidate"]}),
        )
        .await
        .expect("get");
    assert!(!loaded.is_error, "{}", loaded.content);
    let body: serde_json::Value = serde_json::from_str(&loaded.content).expect("json");
    assert_eq!(body["body"], "# repo:docs\n\nfrom the plugin");

    // An unknown provider index is an error, not a panic.
    let missing = connection
        .backend
        .call_tool("__dshr_skills", json!({"action": "get", "index": 7}))
        .await
        .expect("missing");
    let missing: serde_json::Value = serde_json::from_str(&missing.content).expect("json");
    assert_eq!(missing["error"], "unknown skill provider");
}

/// The plugin's exported `Config` schema becomes a settings namespace: the user
/// layer reaches `apply`, `configure({auto:false})` flips the page policy, and a
/// second `configure` on the same instance is refused (C5.6a).
#[tokio::test]
async fn plugin_config_is_a_settings_namespace() {
    if std::process::Command::new("node")
        .arg("--version")
        .output()
        .is_err()
    {
        eprintln!("node is not installed; skipping Cordis sidecar test");
        return;
    }
    let dir = tempfile::tempdir().expect("tempdir");
    std::fs::create_dir_all(dir.path().join("cordis")).expect("cordis dir");
    std::fs::write(
        dir.path().join("cordis/settings.json"),
        r#"{"settings-demo": {"level": "debug"}}"#,
    )
    .expect("settings document");
    std::fs::write(
        dir.path().join("package.json"),
        r#"{"name": "settings-demo"}"#,
    )
    .expect("manifest");
    std::fs::write(
        dir.path().join("plugin.mjs"),
        r#"
export const Config = Object.assign(
  (value = {}) => ({ level: "info", retries: 2, ...value }),
  { toJSON: () => ({ type: "object", properties: { level: { type: "string" } } }) },
);

export default {
  apply(ctx, config) {
    ctx.settings.configure({ auto: false });
    let second = "";
    try {
      ctx.settings.configure({ auto: true });
    } catch (error) {
      second = String(error && error.message ? error.message : error);
    }
    ctx.tool({
      name: "config_probe",
      description: "config",
      handler: async () =>
        JSON.stringify({
          config,
          second,
          described: ctx.settings.describe().map((item) => ({
            ns: item.ns,
            autoGenerate: item.autoGenerate,
            value: item.value,
          })),
        }),
    });
  },
};
"#,
    )
    .expect("plugin");

    let connection = connect(
        CordisPluginSpec {
            name: "settings-config".into(),
            entry: "plugin.mjs".into(),
            root: dir.path().to_path_buf(),
            env: Default::default(),
            grants: dshr_config::CordisGrants::default(),
        },
        dir.path(),
    )
    .await
    .expect("connect");
    let tool = connection
        .tools
        .iter()
        .find(|tool| tool.name() == "cordis__settings-config__config_probe")
        .expect("probe tool");
    let ctx = ToolCtx {
        cwd: dir.path().to_path_buf(),
        session_id: SessionId::new(),
        output_limit: 10_000,
        spill_dir: dir.path().join("spills"),
        cancel: CancellationToken::new(),
        prompt: None,
    };
    let content = tool.execute(&ctx, json!({})).await.expect("call").content;
    let value: serde_json::Value = serde_json::from_str(&content).expect("json");

    // The user layer wins over the schema default, and defaults still fill gaps.
    assert_eq!(value["config"]["level"], json!("debug"), "{value}");
    assert_eq!(value["config"]["retries"], json!(2), "{value}");
    // The namespace is the package name and the plugin owns its page.
    assert_eq!(
        value["described"][0]["ns"],
        json!("settings-demo"),
        "{value}"
    );
    assert_eq!(
        value["described"][0]["autoGenerate"],
        json!(false),
        "{value}"
    );
    assert_eq!(
        value["described"][0]["value"]["level"],
        json!("debug"),
        "{value}"
    );
    // One policy per plugin instance, like the reference.
    assert!(
        value["second"]
            .as_str()
            .unwrap_or_default()
            .contains("already configured"),
        "{value}"
    );
}

/// Config-form mutations adopt an external writer's document and honor its
/// revision; a held `<file>.lock` (the server relay uses the same sentinel)
/// makes the sidecar fail instead of racing it (C5.6b fix).
#[tokio::test]
async fn config_forms_adopt_external_writes_and_share_the_lock() {
    if std::process::Command::new("node")
        .arg("--version")
        .output()
        .is_err()
    {
        eprintln!("node is not installed; skipping Cordis sidecar test");
        return;
    }
    let dir = tempfile::tempdir().expect("tempdir");
    let forms = dir.path().join("cordis/config-forms");
    std::fs::create_dir_all(&forms).expect("forms dir");
    let document = forms.join("%40scope%2Fforms.json");
    std::fs::write(&document, r#"{"value":{"external":"kept"},"revision":7}"#)
        .expect("external document");
    std::fs::write(dir.path().join("package.json"), r#"{"name": "forms-demo"}"#).expect("manifest");
    std::fs::write(
        dir.path().join("plugin.mjs"),
        r#"
export default {
  apply(ctx) {
    ctx.tool({
      name: "form_mutate",
      description: "mutate a config form",
      inputSchema: { type: "object" },
      handler: async (args) => {
        const form = ctx.get("configForms").get(args.entry);
        const ok = await form.mutate(args.ops, args.expected);
        return JSON.stringify({ ok, snapshot: form.getSnapshot() });
      },
    });
  },
};
"#,
    )
    .expect("plugin");

    let mut env = std::collections::BTreeMap::new();
    env.insert("DSHR_CONFIG_FORM_LOCK_MS".to_owned(), "50".to_owned());
    let connection = connect(
        CordisPluginSpec {
            name: "forms".into(),
            entry: "plugin.mjs".into(),
            root: dir.path().to_path_buf(),
            env,
            grants: dshr_config::CordisGrants::default(),
        },
        dir.path(),
    )
    .await
    .expect("connect");
    let tool = connection
        .tools
        .iter()
        .find(|tool| tool.name() == "cordis__forms__form_mutate")
        .expect("mutate tool");
    let ctx = ToolCtx {
        cwd: dir.path().to_path_buf(),
        session_id: SessionId::new(),
        output_limit: 10_000,
        spill_dir: dir.path().join("spills"),
        cancel: CancellationToken::new(),
        prompt: None,
    };
    let ops = json!([{"op": "set", "path": ["level"], "value": "debug"}]);

    // The on-disk revision (7) wins over the caller's stale expectation (3).
    let stale = tool
        .execute(
            &ctx,
            json!({"entry": "@scope/forms", "ops": ops, "expected": 3}),
        )
        .await
        .expect("stale")
        .content;
    let stale: serde_json::Value = serde_json::from_str(&stale).expect("json");
    assert_eq!(stale["ok"], json!(false), "{stale}");

    // A fresh expectation keeps the external value and bumps the revision.
    let applied = tool
        .execute(
            &ctx,
            json!({"entry": "@scope/forms", "ops": ops, "expected": 7}),
        )
        .await
        .expect("applied")
        .content;
    let applied: serde_json::Value = serde_json::from_str(&applied).expect("json");
    assert_eq!(applied["ok"], json!(true), "{applied}");
    assert_eq!(applied["snapshot"]["revision"], json!(8));
    assert_eq!(applied["snapshot"]["value"]["external"], json!("kept"));
    assert_eq!(applied["snapshot"]["value"]["level"], json!("debug"));
    let stored = std::fs::read_to_string(&document).expect("stored");
    assert!(stored.contains("\"revision\": 8"), "{stored}");

    // The server relay holds the same `<file>.lock`; a held sentinel wins.
    let lock = document.with_extension("json.lock");
    std::fs::write(&lock, "server").expect("lock");
    let busy = tokio::time::timeout(
        std::time::Duration::from_secs(2),
        tool.execute(
            &ctx,
            json!({"entry": "@scope/forms", "ops": ops, "expected": 8}),
        ),
    )
    .await
    .expect("lock timeout is bounded")
    .expect("busy")
    .content;
    let busy: serde_json::Value = serde_json::from_str(&busy).expect("json");
    assert_eq!(busy["ok"], json!(false), "{busy}");
    std::fs::remove_file(&lock).expect("release");
}

/// A legacy `settings.yaml` is imported before the sidecar boots: the plugin's
/// `Config` sees the YAML user layer, and the source is moved aside so the JSON
/// document becomes authoritative (C5.6d).
#[tokio::test]
async fn legacy_settings_yaml_reaches_the_plugin() {
    if std::process::Command::new("node")
        .arg("--version")
        .output()
        .is_err()
    {
        eprintln!("node is not installed; skipping Cordis sidecar test");
        return;
    }
    let dir = tempfile::tempdir().expect("tempdir");
    std::fs::create_dir_all(dir.path().join("cordis")).expect("cordis dir");
    std::fs::write(
        dir.path().join("cordis/settings.yaml"),
        "legacy-settings-demo:\n  level: debug\n",
    )
    .expect("settings.yaml");
    std::fs::write(
        dir.path().join("package.json"),
        r#"{"name": "legacy-settings-demo"}"#,
    )
    .expect("manifest");
    std::fs::write(
        dir.path().join("plugin.mjs"),
        r#"
export const Config = Object.assign(
  (value = {}) => ({ level: "info", ...value }),
  { toJSON: () => ({ type: "object", properties: { level: { type: "string" } } }) },
);

export default {
  apply(ctx, config) {
    ctx.tool({
      name: "config_probe",
      description: "config",
      handler: async () => JSON.stringify({ config }),
    });
  },
};
"#,
    )
    .expect("plugin");

    let connection = connect(
        CordisPluginSpec {
            name: "legacy".into(),
            entry: "plugin.mjs".into(),
            root: dir.path().to_path_buf(),
            env: Default::default(),
            grants: dshr_config::CordisGrants::default(),
        },
        dir.path(),
    )
    .await
    .expect("connect");
    let tool = connection
        .tools
        .iter()
        .find(|tool| tool.name() == "cordis__legacy__config_probe")
        .expect("probe tool");
    let ctx = ToolCtx {
        cwd: dir.path().to_path_buf(),
        session_id: SessionId::new(),
        output_limit: 10_000,
        spill_dir: dir.path().join("spills"),
        cancel: CancellationToken::new(),
        prompt: None,
    };
    let content = tool.execute(&ctx, json!({})).await.expect("call").content;
    let value: serde_json::Value = serde_json::from_str(&content).expect("json");
    assert_eq!(value["config"]["level"], json!("debug"), "{value}");

    let stored =
        std::fs::read_to_string(dir.path().join("cordis/settings.json")).expect("settings.json");
    assert!(stored.contains("\"level\": \"debug\""), "{stored}");
    assert!(dir.path().join("cordis/settings.yaml.imported").exists());
    assert!(!dir.path().join("cordis/settings.yaml").exists());
}

/// `role('secret')` fields are stripped from a descriptor and reported as
/// positions with their set/unset state (C5.6b, port of the reference redact).
#[tokio::test]
async fn settings_descriptors_redact_secret_fields() {
    if std::process::Command::new("node")
        .arg("--version")
        .output()
        .is_err()
    {
        eprintln!("node is not installed; skipping Cordis sidecar test");
        return;
    }
    let dir = tempfile::tempdir().expect("tempdir");
    std::fs::write(
        dir.path().join("plugin.mjs"),
        r#"
// A schemastery-shaped node: callable with defaults, with `type`/`dict`/`meta`
// on the function, exactly like a real `Config` schema.
const Config = Object.assign(
  (value = {}) => ({ api_key: "", region: "eu", ...value }),
  {
    type: "object",
    dict: {
      api_key: { meta: { role: "secret" } },
      region: { type: "string" },
    },
    toJSON: () => ({ type: "object", properties: { region: { type: "string" } } }),
  },
);

export { Config };

export default {
  apply(ctx) {
    ctx.tool({
      name: "describe",
      description: "settings",
      inputSchema: { type: "object" },
      handler: async () =>
        JSON.stringify(
          ctx.settings.describe().map((item) => ({
            ns: item.ns,
            value: item.value,
            secrets: item.secrets,
            user: item.user,
          })),
        ),
    });
  },
};
"#,
    )
    .expect("plugin");
    std::fs::create_dir_all(dir.path().join("cordis")).expect("cordis dir");
    std::fs::write(
        dir.path().join("cordis/settings.json"),
        r#"{"redact-demo": {"api_key": "sk-live-should-not-leak", "region": "us"}}"#,
    )
    .expect("settings document");
    std::fs::write(
        dir.path().join("package.json"),
        r#"{"name": "redact-demo"}"#,
    )
    .expect("manifest");

    let connection = connect(
        CordisPluginSpec {
            name: "redact".into(),
            entry: "plugin.mjs".into(),
            root: dir.path().to_path_buf(),
            env: Default::default(),
            grants: dshr_config::CordisGrants::default(),
        },
        dir.path(),
    )
    .await
    .expect("connect");
    let tool = connection
        .tools
        .iter()
        .find(|tool| tool.name() == "cordis__redact__describe")
        .expect("describe tool");
    let ctx = ToolCtx {
        cwd: dir.path().to_path_buf(),
        session_id: SessionId::new(),
        output_limit: 10_000,
        spill_dir: dir.path().join("spills"),
        cancel: CancellationToken::new(),
        prompt: None,
    };
    let content = tool.execute(&ctx, json!({})).await.expect("call").content;
    assert!(
        !content.contains("sk-live-should-not-leak"),
        "the secret must not reach the descriptor: {content}"
    );
    let value: serde_json::Value = serde_json::from_str(&content).expect("json");
    let descriptor = &value[0];
    assert_eq!(descriptor["ns"], json!("redact-demo"));
    assert_eq!(descriptor["value"]["region"], json!("us"));
    assert!(descriptor["value"].get("api_key").is_none(), "{descriptor}");
    assert_eq!(descriptor["secrets"][0]["path"], json!(["api_key"]));
    assert_eq!(descriptor["secrets"][0]["set"], json!(true));
    // The raw user section is redacted as well.
    assert!(descriptor["user"].get("api_key").is_none(), "{descriptor}");
}

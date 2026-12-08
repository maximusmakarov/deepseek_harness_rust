use assert_cmd::Command;
use predicates::prelude::*;

fn dshr() -> Command {
    Command::cargo_bin("dshr").expect("dshr binary")
}

#[test]
fn version_is_reported() {
    dshr()
        .arg("--version")
        .assert()
        .success()
        .stdout(predicate::str::contains(env!("CARGO_PKG_VERSION")));
}

#[test]
fn doctor_json_works_without_config() {
    let dir = tempfile::tempdir().expect("tempdir");
    let output = dshr()
        .args([
            "--home",
            dir.path().to_str().expect("utf8"),
            "doctor",
            "--json",
        ])
        .output()
        .expect("run doctor");

    assert!(output.status.success());
    let report: serde_json::Value = serde_json::from_slice(&output.stdout).expect("valid json");
    assert_eq!(report["status"], "ok");
    assert_eq!(report["config_found"], false);
    assert_eq!(report["sandbox"], "n/a (M5)");
    assert_eq!(report["provider"], "deepseek-account");
}

#[test]
fn config_show_applies_user_layer() {
    let dir = tempfile::tempdir().expect("tempdir");
    std::fs::write(
        dir.path().join("config.yaml"),
        "model:\n  provider: openai-compatible\n  name: deepseek-v4-pro\n",
    )
    .expect("write config");

    let output = dshr()
        .args([
            "--home",
            dir.path().to_str().expect("utf8"),
            "config",
            "show",
            "--json",
        ])
        .output()
        .expect("run config show");

    assert!(output.status.success());
    let config: serde_json::Value = serde_json::from_slice(&output.stdout).expect("valid json");
    assert_eq!(config["model"]["provider"], "openai-compatible");
    assert_eq!(config["model"]["name"], "deepseek-v4-pro");
}

#[test]
fn schema_is_valid_json() {
    let dir = tempfile::tempdir().expect("tempdir");
    let output = dshr()
        .args([
            "--home",
            dir.path().to_str().expect("utf8"),
            "config",
            "show",
            "--schema",
        ])
        .output()
        .expect("run schema");

    assert!(output.status.success());
    let schema: serde_json::Value = serde_json::from_slice(&output.stdout).expect("valid json");
    assert!(schema["properties"]["model"].is_object(), "{schema}");
}

#[test]
fn missing_patch_fails_with_exit_code_2() {
    let dir = tempfile::tempdir().expect("tempdir");
    dshr()
        .args([
            "--home",
            dir.path().to_str().expect("utf8"),
            "--patch",
            dir.path().join("absent.yaml").to_str().expect("utf8"),
            "config",
            "show",
        ])
        .assert()
        .code(2)
        .stderr(predicate::str::contains("patch file does not exist"));
}

#[test]
fn invalid_config_fails_loudly() {
    let dir = tempfile::tempdir().expect("tempdir");
    std::fs::write(dir.path().join("config.yaml"), "tools:\n  max_paralel: 4\n")
        .expect("write config");

    dshr()
        .args([
            "--home",
            dir.path().to_str().expect("utf8"),
            "config",
            "show",
        ])
        .assert()
        .code(2)
        .stderr(predicate::str::contains("max_paralel"));
}

#[test]
fn doctor_reports_invalid_config() {
    let dir = tempfile::tempdir().expect("tempdir");
    std::fs::write(dir.path().join("config.yaml"), "version: 2\n").expect("write config");

    dshr()
        .args(["--home", dir.path().to_str().expect("utf8"), "doctor"])
        .assert()
        .code(1)
        .stdout(predicate::str::contains("status: error"))
        .stdout(predicate::str::contains("unsupported config version"));
}

#[test]
fn config_show_yaml_by_default() {
    let dir = tempfile::tempdir().expect("tempdir");
    dshr()
        .args([
            "--home",
            dir.path().to_str().expect("utf8"),
            "config",
            "show",
        ])
        .assert()
        .success()
        .stdout(predicate::str::contains("version: 1"))
        .stdout(predicate::str::contains("provider: deepseek-account"));
}

fn write_cassette(dir: &std::path::Path) -> std::path::PathBuf {
    let path = dir.join("cassette.json");
    std::fs::write(
        &path,
        r#"{"model":"deepseek-flash","chunks":[
            {"type":"start","model":"deepseek-flash"},
            {"type":"text_delta","text":"pong"},
            {"type":"usage","usage":{"input_tokens":5,"output_tokens":1,"cache_creation_input_tokens":0,"cache_read_input_tokens":0}},
            {"type":"done","stop_reason":"end_turn"}]}"#,
    )
    .expect("write cassette");
    path
}

#[test]
fn run_replays_cassette_and_persists_session() {
    let dir = tempfile::tempdir().expect("tempdir");
    let cassette = write_cassette(dir.path());

    dshr()
        .args([
            "--home",
            dir.path().to_str().expect("utf8"),
            "run",
            "--cassette",
            cassette.to_str().expect("utf8"),
            "--model",
            "deepseek-flash",
            "hi",
        ])
        .assert()
        .success()
        .stdout(predicate::str::contains("pong"));

    let output = dshr()
        .args([
            "--home",
            dir.path().to_str().expect("utf8"),
            "sessions",
            "list",
            "--json",
        ])
        .output()
        .expect("list sessions");
    let sessions: serde_json::Value = serde_json::from_slice(&output.stdout).expect("valid json");
    assert_eq!(sessions.as_array().expect("array").len(), 1);
    assert_eq!(sessions[0]["turns"], 1);
    assert_eq!(sessions[0]["model"], "deepseek-flash");
}

#[test]
fn run_json_mode_returns_structured_result() {
    let dir = tempfile::tempdir().expect("tempdir");
    let cassette = write_cassette(dir.path());

    let output = dshr()
        .args([
            "--home",
            dir.path().to_str().expect("utf8"),
            "run",
            "--json",
            "--cassette",
            cassette.to_str().expect("utf8"),
            "--model",
            "deepseek-flash",
            "hi",
        ])
        .output()
        .expect("run");

    assert!(output.status.success());
    let result: serde_json::Value = serde_json::from_slice(&output.stdout).expect("valid json");
    assert_eq!(result["text"], "pong");
    assert_eq!(result["usage"]["input_tokens"], 5);
    assert!(
        result["session_id"]
            .as_str()
            .expect("id")
            .starts_with("ses_")
    );
}

#[test]
fn sessions_export_markdown_contains_turn() {
    let dir = tempfile::tempdir().expect("tempdir");
    let cassette = write_cassette(dir.path());

    dshr()
        .args([
            "--home",
            dir.path().to_str().expect("utf8"),
            "run",
            "--cassette",
            cassette.to_str().expect("utf8"),
            "--model",
            "deepseek-flash",
            "hi",
        ])
        .assert()
        .success();

    let listed = dshr()
        .args([
            "--home",
            dir.path().to_str().expect("utf8"),
            "sessions",
            "list",
            "--json",
        ])
        .output()
        .expect("list");
    let sessions: serde_json::Value = serde_json::from_slice(&listed.stdout).expect("json");
    let id = sessions[0]["id"].as_str().expect("id");

    dshr()
        .args([
            "--home",
            dir.path().to_str().expect("utf8"),
            "sessions",
            "export",
            id,
        ])
        .assert()
        .success()
        .stdout(predicate::str::contains("## User"))
        .stdout(predicate::str::contains("pong"));
}

#[test]
fn run_records_a_replayable_cassette() {
    let dir = tempfile::tempdir().expect("tempdir");
    let cassette = write_cassette(dir.path());
    let recorded = dir.path().join("recorded.json");

    dshr()
        .args([
            "--home",
            dir.path().to_str().expect("utf8"),
            "run",
            "--cassette",
            cassette.to_str().expect("utf8"),
            "--record",
            recorded.to_str().expect("utf8"),
            "--model",
            "deepseek-flash",
            "hi",
        ])
        .assert()
        .success();

    let text = std::fs::read_to_string(&recorded).expect("recorded cassette");
    let value: serde_json::Value = serde_json::from_str(&text).expect("json");
    assert_eq!(value["model"], "deepseek-flash");
    let calls = value["calls"].as_array().expect("calls");
    assert_eq!(calls.len(), 1);
    assert!(calls[0].as_array().expect("chunks").len() >= 2);

    dshr()
        .args([
            "--home",
            dir.path().to_str().expect("utf8"),
            "run",
            "--cassette",
            recorded.to_str().expect("utf8"),
            "--model",
            "deepseek-flash",
            "again",
        ])
        .assert()
        .success()
        .stdout(predicate::str::contains("pong"));
}

#[test]
fn run_resumes_existing_session() {
    let dir = tempfile::tempdir().expect("tempdir");
    let cassette = write_cassette(dir.path());
    let home = dir.path().to_str().expect("utf8");

    dshr()
        .args([
            "--home",
            home,
            "run",
            "--cassette",
            cassette.to_str().expect("utf8"),
            "--model",
            "deepseek-flash",
            "first",
        ])
        .assert()
        .success();

    let listed = dshr()
        .args(["--home", home, "sessions", "list", "--json"])
        .output()
        .expect("list");
    let sessions: serde_json::Value = serde_json::from_slice(&listed.stdout).expect("json");
    let id = sessions[0]["id"].as_str().expect("id");

    dshr()
        .args([
            "--home",
            home,
            "run",
            "--session",
            id,
            "--cassette",
            cassette.to_str().expect("utf8"),
            "--model",
            "deepseek-flash",
            "second",
        ])
        .assert()
        .success();

    let shown = dshr()
        .args(["--home", home, "sessions", "show", id])
        .output()
        .expect("show");
    let text = String::from_utf8_lossy(&shown.stdout);
    assert_eq!(text.matches("## User").count(), 2, "{text}");
    assert_eq!(text.matches("## Assistant").count(), 2, "{text}");
}

#[test]
fn run_executes_tool_loop_from_cassette() {
    let dir = tempfile::tempdir().expect("tempdir");
    let cassette = dir.path().join("tools.json");
    std::fs::write(
        &cassette,
        r#"{"model":"deepseek-flash","calls":[
          [
            {"type":"start","model":"deepseek-flash"},
            {"type":"tool_use_start","index":0,"id":"call_1","name":"read"},
            {"type":"tool_input_delta","index":0,"json":"{\"path\":\"Cargo.toml\"}"},
            {"type":"done","stop_reason":"tool_use"}
          ],
          [
            {"type":"start","model":"deepseek-flash"},
            {"type":"text_delta","text":"done"},
            {"type":"done","stop_reason":"end_turn"}
          ]
        ]}"#,
    )
    .expect("write cassette");

    dshr()
        .args([
            "--home",
            dir.path().to_str().expect("utf8"),
            "run",
            "--cassette",
            cassette.to_str().expect("utf8"),
            "--model",
            "deepseek-flash",
            "read",
        ])
        .assert()
        .success()
        .stdout(predicate::str::contains("done"));

    let listed = dshr()
        .args([
            "--home",
            dir.path().to_str().expect("utf8"),
            "sessions",
            "list",
            "--json",
        ])
        .output()
        .expect("list");
    let sessions: serde_json::Value = serde_json::from_slice(&listed.stdout).expect("json");
    assert_eq!(sessions[0]["turns"], 1);
}

#[test]
fn sessions_support_title_search_fork_and_rewind() {
    let dir = tempfile::tempdir().expect("tempdir");
    let cassette = write_cassette(dir.path());
    let home = dir.path().to_str().expect("utf8");

    for prompt in ["first", "second"] {
        dshr()
            .args([
                "--home",
                home,
                "run",
                "--cassette",
                cassette.to_str().expect("utf8"),
                "--model",
                "deepseek-flash",
                prompt,
            ])
            .assert()
            .success();
    }

    let listed = dshr()
        .args(["--home", home, "sessions", "list", "--json"])
        .output()
        .expect("list");
    let sessions: serde_json::Value = serde_json::from_slice(&listed.stdout).expect("json");
    let id = sessions[0]["id"].as_str().expect("id");

    dshr()
        .args(["--home", home, "sessions", "title", id, "demo"])
        .assert()
        .success()
        .stdout(predicate::str::contains("demo"));

    let searched = dshr()
        .args(["--home", home, "sessions", "search", "pong", "--json"])
        .output()
        .expect("search");
    let hits: serde_json::Value = serde_json::from_slice(&searched.stdout).expect("json");
    assert!(hits.as_array().expect("hits").len() >= 2);

    let forked = dshr()
        .args(["--home", home, "sessions", "fork", id, "--at", "5"])
        .output()
        .expect("fork");
    let fork_id = String::from_utf8_lossy(&forked.stdout).trim().to_owned();
    assert!(fork_id.starts_with("ses_"));

    dshr()
        .args(["--home", home, "sessions", "rewind", id, "--turn", "1"])
        .assert()
        .success()
        .stdout(predicate::str::contains("1 turn(s)"));

    let shown = dshr()
        .args(["--home", home, "sessions", "show", id])
        .output()
        .expect("show");
    let text = String::from_utf8_lossy(&shown.stdout);
    assert_eq!(text.matches("## User").count(), 1, "{text}");
}

#[test]
fn prompt_includes_agents_md_and_skills() {
    let dir = tempfile::tempdir().expect("tempdir");
    let home = dir.path().join("home");
    let project = dir.path().join("project");
    std::fs::create_dir_all(&home).expect("home");
    std::fs::create_dir_all(&project).expect("project");
    std::fs::write(project.join("AGENTS.md"), "PROJECT RULES").expect("agents");
    let skill = home.join("skills/rust");
    std::fs::create_dir_all(&skill).expect("skill dir");
    std::fs::write(
        skill.join("SKILL.md"),
        "---\nname: rust\ndescription: Rust guidelines\n---\nUse cargo fmt.\n",
    )
    .expect("skill");

    let output = dshr()
        .current_dir(&project)
        .args(["--home", home.to_str().expect("utf8"), "prompt"])
        .output()
        .expect("prompt");
    assert!(output.status.success());
    let prompt = String::from_utf8_lossy(&output.stdout);
    assert!(prompt.contains("PROJECT RULES"), "{prompt}");
    assert!(prompt.contains("rust: Rust guidelines"), "{prompt}");
    assert!(prompt.contains("- read"), "{prompt}");
    assert!(prompt.contains("- skill"), "{prompt}");
}

#[test]
fn mcp_failure_does_not_block_prompt() {
    let dir = tempfile::tempdir().expect("tempdir");
    std::fs::write(
        dir.path().join("config.yaml"),
        "mcp:\n  servers:\n    - name: broken\n      command: dshr-no-such-command\n",
    )
    .expect("config");

    dshr()
        .args(["--home", dir.path().to_str().expect("utf8"), "prompt"])
        .assert()
        .success()
        .stdout(predicate::str::contains("## Tools"));
}

#[test]
fn run_delegates_to_subagent_from_cassette() {
    let dir = tempfile::tempdir().expect("tempdir");
    let cassette = dir.path().join("subagent.json");
    std::fs::write(
        &cassette,
        r#"{"model":"deepseek-flash","calls":[
          [
            {"type":"start","model":"deepseek-flash"},
            {"type":"tool_use_start","index":0,"id":"call_1","name":"subagent"},
            {"type":"tool_input_delta","index":0,"json":"{\"prompt\":\"child task\"}"},
            {"type":"done","stop_reason":"tool_use"}
          ],
          [
            {"type":"start","model":"deepseek-flash"},
            {"type":"text_delta","text":"child result"},
            {"type":"done","stop_reason":"end_turn"}
          ],
          [
            {"type":"start","model":"deepseek-flash"},
            {"type":"text_delta","text":"done"},
            {"type":"done","stop_reason":"end_turn"}
          ]
        ]}"#,
    )
    .expect("cassette");

    dshr()
        .args([
            "--home",
            dir.path().to_str().expect("utf8"),
            "run",
            "--danger",
            "--cassette",
            cassette.to_str().expect("utf8"),
            "--model",
            "deepseek-flash",
            "delegate",
        ])
        .assert()
        .success()
        .stdout(predicate::str::contains("done"));

    let listed = dshr()
        .args([
            "--home",
            dir.path().to_str().expect("utf8"),
            "sessions",
            "list",
            "--json",
        ])
        .output()
        .expect("list");
    let sessions: serde_json::Value = serde_json::from_slice(&listed.stdout).expect("json");
    assert_eq!(sessions.as_array().expect("sessions").len(), 2);

    let searched = dshr()
        .args([
            "--home",
            dir.path().to_str().expect("utf8"),
            "sessions",
            "search",
            "child result",
            "--json",
        ])
        .output()
        .expect("search");
    let hits: serde_json::Value = serde_json::from_slice(&searched.stdout).expect("json");
    assert!(!hits.as_array().expect("hits").is_empty());
}

#[test]
fn plugin_manager_adds_lists_and_removes_mcp_servers() {
    let dir = tempfile::tempdir().expect("tempdir");
    let home = dir.path().to_str().expect("utf8");

    dshr()
        .args([
            "--home",
            home,
            "plugin",
            "add",
            "fs",
            "--command",
            "npx",
            "--arg",
            "-y",
            "--arg",
            "@modelcontextprotocol/server-filesystem",
            "--arg",
            ".",
        ])
        .assert()
        .success();

    let listed = dshr()
        .args(["--home", home, "plugin", "list", "--json"])
        .output()
        .expect("list");
    let servers: serde_json::Value = serde_json::from_slice(&listed.stdout).expect("json");
    assert_eq!(servers[0]["name"], "fs");
    assert_eq!(servers[0]["command"], "npx");

    dshr()
        .args(["--home", home, "plugin", "remove", "fs"])
        .assert()
        .success();

    dshr()
        .args(["--home", home, "plugin", "list"])
        .assert()
        .success()
        .stdout(predicate::str::contains("(no plugins)"));
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
#[test]
fn sandbox_blocks_writes_outside_workspace() {
    let home = tempfile::tempdir().expect("home");
    let project = home.path().join("project");
    std::fs::create_dir_all(&project).expect("project");
    let outside = format!("dshr-outside-{}.txt", uuid::Uuid::new_v4().simple());
    let command = if cfg!(windows) {
        format!("cd /d \"%USERPROFILE%\" && echo no > {outside}")
    } else {
        format!("cd \"$HOME\" && echo no > {outside}")
    };
    let cassette = home.path().join("sandbox.json");
    let cassette_json = serde_json::json!({
        "model": "deepseek-flash",
        "calls": [
            [
                {"type": "start", "model": "deepseek-flash"},
                {"type": "tool_use_start", "index": 0, "id": "call_1", "name": "bash"},
                {"type": "tool_input_delta", "index": 0, "json": serde_json::json!({"command": command}).to_string()},
                {"type": "done", "stop_reason": "tool_use"}
            ],
            [
                {"type": "start", "model": "deepseek-flash"},
                {"type": "text_delta", "text": "done"},
                {"type": "done", "stop_reason": "end_turn"}
            ]
        ]
    });
    std::fs::write(&cassette, serde_json::to_vec(&cassette_json).expect("json")).expect("cassette");

    dshr()
        .current_dir(&project)
        .args([
            "--home",
            home.path().to_str().expect("utf8"),
            "run",
            "--yes",
            "--cassette",
            cassette.to_str().expect("utf8"),
            "--model",
            "deepseek-flash",
            "try escape",
        ])
        .assert()
        .success()
        .stdout(predicate::str::contains("done"));

    let user_home = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" })
        .map(std::path::PathBuf::from)
        .expect("user home");
    assert!(!user_home.join(&outside).exists());
}

#[test]
fn run_executes_workflow_from_cassette() {
    let home = tempfile::tempdir().expect("home");
    let project = tempfile::tempdir().expect("project");
    let workflow_dir = project.path().join(".dshr/workflows");
    std::fs::create_dir_all(&workflow_dir).expect("workflow dir");
    std::fs::write(
        workflow_dir.join("demo.yaml"),
        "name: demo\nsteps:\n  - id: a\n    prompt: do the work\n",
    )
    .expect("workflow");

    let cassette = home.path().join("workflow.json");
    std::fs::write(
        &cassette,
        r#"{"model":"deepseek-flash","calls":[
          [
            {"type":"start","model":"deepseek-flash"},
            {"type":"tool_use_start","index":0,"id":"call_1","name":"workflow"},
            {"type":"tool_input_delta","index":0,"json":"{\"name\":\"demo\"}"},
            {"type":"done","stop_reason":"tool_use"}
          ],
          [
            {"type":"start","model":"deepseek-flash"},
            {"type":"text_delta","text":"child result"},
            {"type":"done","stop_reason":"end_turn"}
          ],
          [
            {"type":"start","model":"deepseek-flash"},
            {"type":"text_delta","text":"done"},
            {"type":"done","stop_reason":"end_turn"}
          ]
        ]}"#,
    )
    .expect("cassette");

    dshr()
        .current_dir(&project)
        .args([
            "--home",
            home.path().to_str().expect("utf8"),
            "run",
            "--danger",
            "--cassette",
            cassette.to_str().expect("utf8"),
            "--model",
            "deepseek-flash",
            "use workflow demo",
        ])
        .assert()
        .success()
        .stdout(predicate::str::contains("done"));

    let listed = dshr()
        .args([
            "--home",
            home.path().to_str().expect("utf8"),
            "sessions",
            "list",
            "--json",
        ])
        .output()
        .expect("list");
    let sessions: serde_json::Value = serde_json::from_slice(&listed.stdout).expect("json");
    assert_eq!(sessions.as_array().expect("sessions").len(), 2);
}

#[test]
fn run_executes_agent_team_from_cassette() {
    let home = tempfile::tempdir().expect("home");
    let project = tempfile::tempdir().expect("project");
    let team_dir = project.path().join(".dshr/teams");
    std::fs::create_dir_all(&team_dir).expect("team dir");
    std::fs::write(
        team_dir.join("demo.yaml"),
        "name: demo\nworkers: 1\ntasks:\n  - id: a\n    title: A\n    prompt: do a\n",
    )
    .expect("team");

    let cassette = home.path().join("team.json");
    std::fs::write(
        &cassette,
        r#"{"model":"deepseek-flash","calls":[
          [
            {"type":"start","model":"deepseek-flash"},
            {"type":"tool_use_start","index":0,"id":"call_1","name":"team"},
            {"type":"tool_input_delta","index":0,"json":"{\"name\":\"demo\"}"},
            {"type":"done","stop_reason":"tool_use"}
          ],
          [
            {"type":"start","model":"deepseek-flash"},
            {"type":"text_delta","text":"task a result"},
            {"type":"done","stop_reason":"end_turn"}
          ],
          [
            {"type":"start","model":"deepseek-flash"},
            {"type":"text_delta","text":"done"},
            {"type":"done","stop_reason":"end_turn"}
          ]
        ]}"#,
    )
    .expect("cassette");

    dshr()
        .current_dir(&project)
        .args([
            "--home",
            home.path().to_str().expect("utf8"),
            "run",
            "--danger",
            "--cassette",
            cassette.to_str().expect("utf8"),
            "--model",
            "deepseek-flash",
            "use team demo",
        ])
        .assert()
        .success()
        .stdout(predicate::str::contains("done"));

    let listed = dshr()
        .args([
            "--home",
            home.path().to_str().expect("utf8"),
            "sessions",
            "list",
            "--json",
        ])
        .output()
        .expect("list");
    let sessions: serde_json::Value = serde_json::from_slice(&listed.stdout).expect("json");
    assert_eq!(sessions.as_array().expect("sessions").len(), 2);
}

#[test]
fn schedule_add_list_disable_and_remove() {
    let dir = tempfile::tempdir().expect("tempdir");
    let home = dir.path().to_str().expect("utf8");

    dshr()
        .args([
            "--home",
            home,
            "schedule",
            "add",
            "--name",
            "sch_demo",
            "--cron",
            "0 */5 * * * *",
            "--prompt",
            "hello",
        ])
        .assert()
        .success()
        .stdout(predicate::str::contains("added sch_demo"));

    dshr()
        .args(["--home", home, "schedule", "list"])
        .assert()
        .success()
        .stdout(predicate::str::contains("sch_demo").and(predicate::str::contains("enabled")));

    dshr()
        .args(["--home", home, "schedule", "disable", "sch_demo"])
        .assert()
        .success();

    dshr()
        .args(["--home", home, "schedule", "list"])
        .assert()
        .success()
        .stdout(predicate::str::contains("disabled"));

    dshr()
        .args(["--home", home, "schedule", "remove", "sch_demo"])
        .assert()
        .success();

    dshr()
        .args(["--home", home, "schedule", "list"])
        .assert()
        .success()
        .stdout(predicate::str::contains("(no schedules)"));
}

#[test]
fn schedule_run_due_executes_and_advances() {
    let home = tempfile::tempdir().expect("home");
    std::fs::write(home.path().join("schedules.yaml"), "[]").expect("schedules");

    let cassette = home.path().join("schedule.json");
    std::fs::write(
        &cassette,
        r#"{"model":"deepseek-flash","calls":[[
          {"type":"start","model":"deepseek-flash"},
          {"type":"text_delta","text":"scheduled ok"},
          {"type":"done","stop_reason":"end_turn"}
        ]]}"#,
    )
    .expect("cassette");

    std::fs::write(home.path().join("schedules.yaml"), "[]").expect("schedules");
    // Insert a due entry after the store has a valid file.
    std::fs::write(
        home.path().join("schedules.yaml"),
        r#"- id: sch_test
  cron: "0 */5 * * * *"
  prompt: hello
  enabled: true
  next_run: "2020-01-01T00:00:00Z"
"#,
    )
    .expect("due schedule");

    dshr()
        .args([
            "--home",
            home.path().to_str().expect("utf8"),
            "schedule",
            "run-due",
            "--now",
            "2030-01-01T00:00:00Z",
            "--cassette",
            cassette.to_str().expect("utf8"),
        ])
        .assert()
        .success()
        .stdout(predicate::str::contains("ran sch_test: scheduled ok"));

    let stored = std::fs::read_to_string(home.path().join("schedules.yaml")).expect("read");
    assert!(stored.contains("2030-01-01T00:05:00Z"), "{stored}");

    let listed = dshr()
        .args([
            "--home",
            home.path().to_str().expect("utf8"),
            "sessions",
            "list",
            "--json",
        ])
        .output()
        .expect("list");
    let sessions: serde_json::Value = serde_json::from_slice(&listed.stdout).expect("json");
    assert_eq!(sessions.as_array().expect("sessions").len(), 1);
    assert_eq!(sessions[0]["title"], "schedule: sch_test");
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
#[test]
fn sandbox_allows_workspace_write() {
    // A nested macOS agent sandbox cannot apply another seatbelt profile
    // (`sandbox_apply: Operation not permitted`); the scenario runs in CI and
    // in a normal terminal, but skipping it here is better than a false red.
    #[cfg(target_os = "macos")]
    {
        let usable = std::process::Command::new("/usr/bin/sandbox-exec")
            .args(["-p", "(version 1)(allow default)", "/usr/bin/true"])
            .status()
            .is_ok_and(|status| status.success());
        if !usable {
            eprintln!("skip: nested sandbox-exec is unavailable in this environment");
            return;
        }
    }
    let home = tempfile::tempdir().expect("home");
    let project = home.path().join("project");
    std::fs::create_dir_all(&project).expect("project");
    let cassette = home.path().join("sandbox-inside.json");
    std::fs::write(
        &cassette,
        r#"{"model":"deepseek-flash","calls":[
          [
            {"type":"start","model":"deepseek-flash"},
            {"type":"tool_use_start","index":0,"id":"call_1","name":"bash"},
            {"type":"tool_input_delta","index":0,"json":"{\"command\":\"echo ok > inside-sandbox.txt\"}"},
            {"type":"done","stop_reason":"tool_use"}
          ],
          [
            {"type":"start","model":"deepseek-flash"},
            {"type":"text_delta","text":"done"},
            {"type":"done","stop_reason":"end_turn"}
          ]
        ]}"#,
    )
    .expect("cassette");

    dshr()
        .current_dir(&project)
        .args([
            "--home",
            home.path().to_str().expect("utf8"),
            "run",
            "--yes",
            "--cassette",
            cassette.to_str().expect("utf8"),
            "--model",
            "deepseek-flash",
            "write inside",
        ])
        .assert()
        .success()
        .stdout(predicate::str::contains("done"));

    assert!(project.join("inside-sandbox.txt").exists());
}

#[test]
fn prompt_respects_tool_allowlist() {
    let dir = tempfile::tempdir().expect("tempdir");
    std::fs::write(
        dir.path().join("config.yaml"),
        "tools:\n  allowed: [read]\n",
    )
    .expect("config");

    dshr()
        .args(["--home", dir.path().to_str().expect("utf8"), "prompt"])
        .assert()
        .success()
        .stdout(predicate::str::contains("- read"))
        .stdout(predicate::str::contains("- bash").not());
}

#[test]
fn run_sets_title_from_first_prompt() {
    let dir = tempfile::tempdir().expect("tempdir");
    let cassette = dir.path().join("title.json");
    std::fs::write(
        &cassette,
        r#"{"model":"deepseek-flash","calls":[[
          {"type":"start","model":"deepseek-flash"},
          {"type":"text_delta","text":"ok"},
          {"type":"done","stop_reason":"end_turn"}
        ]]}"#,
    )
    .expect("cassette");

    dshr()
        .args([
            "--home",
            dir.path().to_str().expect("utf8"),
            "run",
            "--cassette",
            cassette.to_str().expect("utf8"),
            "--model",
            "deepseek-flash",
            "title me",
        ])
        .assert()
        .success();

    let listed = dshr()
        .args([
            "--home",
            dir.path().to_str().expect("utf8"),
            "sessions",
            "list",
            "--json",
        ])
        .output()
        .expect("list");
    let sessions: serde_json::Value = serde_json::from_slice(&listed.stdout).expect("json");
    assert_eq!(sessions[0]["title"], "title me");
}

#[cfg(target_os = "linux")]
#[test]
fn sandbox_blocks_network_syscalls() {
    let home = tempfile::tempdir().expect("home");
    let project = home.path().join("project");
    std::fs::create_dir_all(&project).expect("project");
    let cassette = home.path().join("network.json");
    std::fs::write(
        &cassette,
        r#"{"model":"deepseek-flash","calls":[
          [
            {"type":"start","model":"deepseek-flash"},
            {"type":"tool_use_start","index":0,"id":"call_1","name":"bash"},
            {"type":"tool_input_delta","index":0,"json":"{\"command\":\"python3 -c 'import socket; socket.socket()'\"}"},
            {"type":"done","stop_reason":"tool_use"}
          ],
          [
            {"type":"start","model":"deepseek-flash"},
            {"type":"text_delta","text":"done"},
            {"type":"done","stop_reason":"end_turn"}
          ]
        ]}"#,
    )
    .expect("cassette");

    dshr()
        .current_dir(&project)
        .args([
            "--home",
            home.path().to_str().expect("utf8"),
            "run",
            "--yes",
            "--cassette",
            cassette.to_str().expect("utf8"),
            "--model",
            "deepseek-flash",
            "network check",
        ])
        .assert()
        .success()
        .stdout(predicate::str::contains("done"));

    assert!(contains_text(
        &home.path().join("sessions"),
        "Operation not permitted"
    ));
}

#[cfg(target_os = "linux")]
fn contains_text(dir: &std::path::Path, needle: &str) -> bool {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return false;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            if contains_text(&path, needle) {
                return true;
            }
        } else if std::fs::read_to_string(&path).is_ok_and(|text| text.contains(needle)) {
            return true;
        }
    }
    false
}

#[test]
fn plugin_manager_supports_http_servers() {
    let dir = tempfile::tempdir().expect("tempdir");
    let home = dir.path().to_str().expect("utf8");

    dshr()
        .args([
            "--home",
            home,
            "plugin",
            "add",
            "remote",
            "--url",
            "https://mcp.example.com/mcp",
        ])
        .assert()
        .success();

    let listed = dshr()
        .args(["--home", home, "plugin", "list", "--json"])
        .output()
        .expect("list");
    let servers: serde_json::Value = serde_json::from_slice(&listed.stdout).expect("json");
    assert_eq!(servers[0]["url"], "https://mcp.example.com/mcp");
}

#[test]
fn sessions_reindex_and_fts_search() {
    let dir = tempfile::tempdir().expect("tempdir");
    let home = dir.path().to_str().expect("utf8");
    let cassette = dir.path().join("fts.json");
    std::fs::write(
        &cassette,
        r#"{"model":"deepseek-flash","calls":[[
          {"type":"start","model":"deepseek-flash"},
          {"type":"text_delta","text":"fts unique needle"},
          {"type":"done","stop_reason":"end_turn"}
        ]]}"#,
    )
    .expect("cassette");

    dshr()
        .args([
            "--home",
            home,
            "run",
            "--cassette",
            cassette.to_str().expect("utf8"),
            "--model",
            "deepseek-flash",
            "hello",
        ])
        .assert()
        .success();

    dshr()
        .args(["--home", home, "sessions", "reindex"])
        .assert()
        .success()
        .stdout(predicate::str::contains("indexed"));

    dshr()
        .args([
            "--home",
            home,
            "sessions",
            "search",
            "unique needle",
            "--fts",
        ])
        .assert()
        .success()
        .stdout(predicate::str::contains("unique needle"));
}

#[test]
fn cli_help_and_outputs_follow_lang() {
    let dir = tempfile::tempdir().expect("home");
    let home = dir.path().to_str().expect("utf8");

    dshr()
        .args(["--home", home, "--lang", "ru", "--help"])
        .assert()
        .success()
        .stdout(predicate::str::contains("Плагины MCP и подпись WASM"));

    dshr()
        .args(["--home", home, "--lang", "ru", "sessions", "list"])
        .assert()
        .success()
        .stdout(predicate::str::contains("СОЗДАНА"));

    dshr()
        .args([
            "--home", home, "--lang", "ru", "sessions", "search", "missing",
        ])
        .assert()
        .success()
        .stdout(predicate::str::contains("совпадений"));

    dshr()
        .args(["--home", home, "sessions", "list"])
        .assert()
        .success()
        .stdout(predicate::str::contains("CREATED"));

    dshr()
        .args(["--lang", "ru", "serve", "--help"])
        .assert()
        .success()
        .stdout(predicate::str::contains("Порт (0 — свободный)"));

    dshr()
        .args(["--lang", "ru", "schedule", "add", "--help"])
        .assert()
        .success()
        .stdout(predicate::str::contains("Cron-выражение"));
}

#[test]
fn release_keygen_sign_and_verify() {
    let dir = tempfile::tempdir().expect("tempdir");
    let key = dir.path().join("release.key");
    dshr()
        .args(["release", "keygen", "--out"])
        .arg(&key)
        .assert()
        .success();
    let secret = std::fs::read_to_string(&key).expect("key");
    let public = dshr()
        .args(["release", "public-key", "--key", secret.trim()])
        .output()
        .expect("public key");
    assert!(public.status.success());
    let public = String::from_utf8(public.stdout).expect("utf8");
    let public = public.trim();
    assert_eq!(public.len(), 64, "{public}");

    let artifact = dir.path().join("SHA256SUMS");
    std::fs::write(&artifact, b"artifact contents\n").expect("artifact");
    dshr()
        .env("DSHR_RELEASE_KEY", secret.trim())
        .args(["release", "sign"])
        .arg(&artifact)
        .assert()
        .success();
    let signature = dir.path().join("SHA256SUMS.sig");
    dshr()
        .args(["release", "verify"])
        .arg(&artifact)
        .args(["--signature"])
        .arg(&signature)
        .args(["--key", public])
        .assert()
        .success();

    std::fs::write(&artifact, b"tampered\n").expect("tamper");
    dshr()
        .args(["release", "verify"])
        .arg(&artifact)
        .args(["--signature"])
        .arg(&signature)
        .args(["--key", public])
        .assert()
        .failure();
}

#[test]
fn safe_mode_skips_external_plugins() {
    let dir = tempfile::tempdir().expect("tempdir");
    let cassette = write_cassette(dir.path());
    dshr()
        .env("RUST_LOG", "warn")
        .args([
            "--safe-mode",
            "--home",
            dir.path().to_str().expect("utf8"),
            "run",
            "--cassette",
            cassette.to_str().expect("utf8"),
            "hello",
        ])
        .assert()
        .success()
        .stderr(predicate::str::contains("safe mode: skipping WASM plugins"))
        .stderr(predicate::str::contains("safe mode: skipping MCP plugins"));
}

fn run_cassette_session(home: &str, dir: &std::path::Path, prompt: &str) -> String {
    let cassette = write_cassette(dir);
    dshr()
        .args([
            "--home",
            home,
            "run",
            "--cassette",
            cassette.to_str().expect("utf8"),
            "--model",
            "deepseek-flash",
            prompt,
        ])
        .assert()
        .success();
    let listed = dshr()
        .args(["--home", home, "sessions", "list", "--json"])
        .output()
        .expect("list sessions");
    let sessions: serde_json::Value = serde_json::from_slice(&listed.stdout).expect("json");
    sessions[0]["id"].as_str().expect("id").to_owned()
}

#[test]
fn sessions_list_empty_state_follows_lang() {
    let dir = tempfile::tempdir().expect("home");
    let home = dir.path().to_str().expect("utf8");

    dshr()
        .args(["--home", home, "--lang", "ru", "sessions", "list"])
        .assert()
        .success()
        .stdout(predicate::str::contains("СОЗДАНА"))
        .stdout(predicate::str::contains("(сессий нет)"))
        .stdout(predicate::str::contains("CREATED").not());

    dshr()
        .args(["--home", home, "--lang", "en", "sessions", "list"])
        .assert()
        .success()
        .stdout(predicate::str::contains("CREATED"))
        .stdout(predicate::str::contains("(no sessions)"))
        .stdout(predicate::str::contains("СОЗДАНА").not());
}

#[test]
fn sessions_show_and_export_follow_lang() {
    let dir = tempfile::tempdir().expect("home");
    let home = dir.path().to_str().expect("utf8");
    let id = run_cassette_session(home, dir.path(), "hi");

    dshr()
        .args(["--home", home, "--lang", "ru", "sessions", "show"])
        .arg(&id)
        .assert()
        .success()
        .stdout(predicate::str::contains("создана:"))
        .stdout(predicate::str::contains("провайдер:"))
        .stdout(predicate::str::contains("## Пользователь"))
        .stdout(predicate::str::contains("## Ассистент"));

    dshr()
        .args(["--home", home, "--lang", "en", "sessions", "show"])
        .arg(&id)
        .assert()
        .success()
        .stdout(predicate::str::contains("created:"))
        .stdout(predicate::str::contains("provider:"))
        .stdout(predicate::str::contains("## User"))
        .stdout(predicate::str::contains("## Assistant"));

    dshr()
        .args(["--home", home, "--lang", "ru", "sessions", "export"])
        .arg(&id)
        .assert()
        .success()
        .stdout(predicate::str::contains("# Сессия"))
        .stdout(predicate::str::contains("- создана:"))
        .stdout(predicate::str::contains("## Пользователь"));

    dshr()
        .args(["--home", home, "--lang", "en", "sessions", "export"])
        .arg(&id)
        .assert()
        .success()
        .stdout(predicate::str::contains("# Session"))
        .stdout(predicate::str::contains("## User"))
        .stdout(predicate::str::contains("## Пользователь").not());
}

#[test]
fn plugin_list_and_keygen_messages_follow_lang() {
    let dir = tempfile::tempdir().expect("home");
    let home = dir.path().to_str().expect("utf8");

    dshr()
        .args(["--home", home, "--lang", "ru", "plugin", "list"])
        .assert()
        .success()
        .stdout(predicate::str::contains("(плагинов нет)"));

    dshr()
        .args(["--home", home, "--lang", "en", "plugin", "list"])
        .assert()
        .success()
        .stdout(predicate::str::contains("(no plugins)"));

    let key = dir.path().join("plugin.key");
    dshr()
        .args(["--home", home, "--lang", "ru", "plugin", "keygen", "--out"])
        .arg(&key)
        .assert()
        .success()
        .stdout(predicate::str::contains("секретный ключ записан"))
        .stdout(predicate::str::contains("публичный ключ:"));

    let key_en = dir.path().join("plugin-en.key");
    dshr()
        .args(["--home", home, "--lang", "en", "plugin", "keygen", "--out"])
        .arg(&key_en)
        .assert()
        .success()
        .stdout(predicate::str::contains("wrote secret key"))
        .stdout(predicate::str::contains("public key:"));
}

#[test]
fn plugin_npm_state_message_follows_lang() {
    let dir = tempfile::tempdir().expect("home");
    let home = dir.path().to_str().expect("utf8");
    std::fs::write(
        dir.path().join("config.yaml"),
        "plugins:\n  cordis:\n    - name: demo\n      entry: /tmp/demo\n      enabled: true\n",
    )
    .expect("config");

    dshr()
        .args([
            "--home",
            home,
            "--profile",
            "default",
            "--lang",
            "ru",
            "plugin",
            "npm",
            "disable",
            "demo",
        ])
        .assert()
        .success()
        .stdout(predicate::str::contains("demo: выключено"));

    dshr()
        .args([
            "--home",
            home,
            "--profile",
            "default",
            "--lang",
            "ru",
            "plugin",
            "npm",
            "enable",
            "demo",
        ])
        .assert()
        .success()
        .stdout(predicate::str::contains("demo: включено"));

    dshr()
        .args([
            "--home",
            home,
            "--profile",
            "default",
            "--lang",
            "en",
            "plugin",
            "npm",
            "disable",
            "demo",
        ])
        .assert()
        .success()
        .stdout(predicate::str::contains("demo: disabled"));
}

#[test]
fn release_messages_follow_lang() {
    let dir = tempfile::tempdir().expect("home");
    let home = dir.path().to_str().expect("utf8");
    let key = dir.path().join("release.key");
    dshr()
        .args(["--home", home, "--lang", "ru", "release", "keygen", "--out"])
        .arg(&key)
        .assert()
        .success()
        .stdout(predicate::str::contains("секретный ключ записан"))
        .stdout(predicate::str::contains("публичный ключ:"));

    let key_en = dir.path().join("release-en.key");
    dshr()
        .args(["--home", home, "--lang", "en", "release", "keygen", "--out"])
        .arg(&key_en)
        .assert()
        .success()
        .stdout(predicate::str::contains("wrote secret key"))
        .stdout(predicate::str::contains("public key:"));
}

#[test]
fn doctor_human_output_follows_lang_and_json_is_unchanged() {
    let dir = tempfile::tempdir().expect("home");
    let home = dir.path().to_str().expect("utf8");

    dshr()
        .args(["--home", home, "--lang", "ru", "doctor"])
        .assert()
        .success()
        .stdout(predicate::str::contains("версия"))
        .stdout(predicate::str::contains("платформа"))
        .stdout(predicate::str::contains("песочница"))
        .stdout(predicate::str::contains("статус"));

    dshr()
        .args(["--home", home, "--lang", "en", "doctor"])
        .assert()
        .success()
        .stdout(predicate::str::contains("version"))
        .stdout(predicate::str::contains("platform"))
        .stdout(predicate::str::contains("sandbox"))
        .stdout(predicate::str::contains("status"));

    let output = dshr()
        .args(["--home", home, "--lang", "ru", "doctor", "--json"])
        .output()
        .expect("doctor json");
    let text = String::from_utf8_lossy(&output.stdout);
    let report: serde_json::Value = serde_json::from_str(&text).expect("valid json");
    assert_eq!(report["status"], "ok");
    assert_eq!(report["sandbox"], "n/a (M5)");
    assert!(!text.contains("версия"), "{text}");
}

#[test]
fn cli_error_prefix_follows_lang_but_error_text_stays_english() {
    let dir = tempfile::tempdir().expect("home");
    let home = dir.path().to_str().expect("utf8");

    dshr()
        .args([
            "--home",
            home,
            "--lang",
            "ru",
            "sessions",
            "show",
            "ses_missing",
        ])
        .assert()
        .failure()
        .code(2)
        .stderr(predicate::str::contains("ошибка[not_found]"))
        .stderr(predicate::str::contains("session 'ses_missing' not found"));

    dshr()
        .args([
            "--home",
            home,
            "--lang",
            "en",
            "sessions",
            "show",
            "ses_missing",
        ])
        .assert()
        .failure()
        .code(2)
        .stderr(predicate::str::contains("error[not_found]"));
}

#[test]
fn run_summary_follows_lang() {
    let dir = tempfile::tempdir().expect("home");
    let home = dir.path().to_str().expect("utf8");
    let cassette = write_cassette(dir.path());

    dshr()
        .args([
            "--home",
            home,
            "--lang",
            "ru",
            "run",
            "--cassette",
            cassette.to_str().expect("utf8"),
            "--model",
            "deepseek-flash",
            "hi",
        ])
        .assert()
        .success()
        .stderr(predicate::str::contains("сессия ses_"))
        .stderr(predicate::str::contains("вход /"))
        .stderr(predicate::str::contains("выход"));

    dshr()
        .args([
            "--home",
            home,
            "--lang",
            "en",
            "run",
            "--cassette",
            cassette.to_str().expect("utf8"),
            "--model",
            "deepseek-flash",
            "hi",
        ])
        .assert()
        .success()
        .stderr(predicate::str::contains("session ses_"))
        .stderr(predicate::str::contains("in /"))
        .stderr(predicate::str::contains("out"));
}

#[test]
fn plugin_npm_and_sessions_import_help_follow_lang() {
    dshr()
        .args(["--lang", "ru", "plugin", "npm", "--help"])
        .assert()
        .success()
        .stdout(predicate::str::contains(
            "Установка и управление npm/Cordis-плагинами",
        ));

    dshr()
        .args(["--lang", "ru", "plugin", "npm", "add", "--help"])
        .assert()
        .success()
        .stdout(predicate::str::contains("npm-спецификация"))
        .stdout(predicate::str::contains(
            "Имя конфига и пакета, если не выводится из спецификации",
        ));

    dshr()
        .args(["--lang", "ru", "sessions", "import", "--help"])
        .assert()
        .success()
        .stdout(predicate::str::contains("Импортировать сессию DSH v4"))
        .stdout(predicate::str::contains("Каталог или файл сессии"));

    dshr()
        .args(["--lang", "en", "plugin", "npm", "--help"])
        .assert()
        .success()
        .stdout(predicate::str::contains(
            "Install and manage npm/Cordis plugins",
        ));

    dshr()
        .args(["--lang", "en", "sessions", "import", "--help"])
        .assert()
        .success()
        .stdout(predicate::str::contains("Import a DSH v4 session"));
}

#[test]
fn json_outputs_do_not_depend_on_lang() {
    let dir = tempfile::tempdir().expect("home");
    let home = dir.path().to_str().expect("utf8");
    let id = run_cassette_session(home, dir.path(), "hi");

    let export = |lang: &str| {
        let output = dshr()
            .args(["--home", home, "--lang", lang, "sessions", "export"])
            .arg(&id)
            .args(["--format", "json"])
            .output()
            .expect("export json");
        assert!(output.status.success());
        output.stdout
    };
    assert_eq!(export("ru"), export("en"));

    let list = |lang: &str| {
        let output = dshr()
            .args(["--home", home, "--lang", lang, "sessions", "list", "--json"])
            .output()
            .expect("list json");
        assert!(output.status.success());
        output.stdout
    };
    assert_eq!(list("ru"), list("en"));
}

/// Builds a tiny `.tar.gz` runtime pack whose executable prints its version.
fn runtime_pack(dir: &std::path::Path, version: &str) -> (std::path::PathBuf, String) {
    use std::io::Write;

    let archive = dir.join(format!("node-v{version}.tar.gz"));
    let file = std::fs::File::create(&archive).expect("create archive");
    let encoder = flate2::write::GzEncoder::new(file, flate2::Compression::fast());
    let mut builder = tar::Builder::new(encoder);
    let body = format!("#!/bin/sh\necho {version}\n");
    let mut header = tar::Header::new_gnu();
    header.set_mode(0o755);
    header.set_size(body.len() as u64);
    header.set_cksum();
    builder
        .append_data(
            &mut header,
            format!("node-v{version}/bin/node"),
            body.as_bytes(),
        )
        .expect("append binary");
    let encoder = builder.into_inner().expect("finish tar");
    let mut encoder = encoder;
    encoder.flush().expect("flush");
    encoder.finish().expect("finish gzip");

    let bytes = std::fs::read(&archive).expect("read archive");
    let digest = ring_sha256(&bytes);
    (archive, digest)
}

/// `dshr-sign` only exposes hex helpers, so the test hashes with the same ring
/// primitive the pack installer uses.
fn ring_sha256(bytes: &[u8]) -> String {
    let digest = ring::digest::digest(&ring::digest::SHA256, bytes);
    digest
        .as_ref()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

#[test]
fn runtime_install_list_and_remove_round_trip() {
    let home = tempfile::tempdir().expect("home");
    let work = tempfile::tempdir().expect("work");
    let home_arg = home.path().to_str().expect("utf8");

    dshr()
        .args(["--home", home_arg, "runtime", "list"])
        .assert()
        .success()
        .stdout(predicate::str::contains("no runtime packs installed"));

    let (archive, sha) = runtime_pack(work.path(), "22.11.0");
    dshr()
        .args([
            "--home",
            home_arg,
            "runtime",
            "install",
            "node@22.11.0",
            "--from",
            archive.to_str().expect("utf8"),
            "--sha256",
            &sha,
        ])
        .assert()
        .success()
        .stdout(predicate::str::contains("installed node@22.11.0"))
        .stdout(predicate::str::contains("active"));

    let output = dshr()
        .args(["--home", home_arg, "runtime", "list", "--json"])
        .output()
        .expect("list");
    assert!(output.status.success());
    let report: serde_json::Value = serde_json::from_slice(&output.stdout).expect("json");
    assert_eq!(report["packs"][0]["engine"], "node");
    assert_eq!(report["packs"][0]["version"], "22.11.0");
    assert_eq!(report["packs"][0]["current"], true);
    let program = report["packs"][0]["program"].as_str().expect("program");
    assert!(
        std::path::Path::new(program).is_file(),
        "pack executable exists"
    );

    dshr()
        .args(["--home", home_arg, "runtime", "remove", "node@22.11.0"])
        .assert()
        .success()
        .stdout(predicate::str::contains("removed node@22.11.0"));
    dshr()
        .args(["--home", home_arg, "runtime", "list"])
        .assert()
        .success()
        .stdout(predicate::str::contains("no runtime packs installed"));
}

/// Builds a tiny `.zip` runtime pack laid out like the Windows Node archive.
fn runtime_zip_pack(dir: &std::path::Path, version: &str) -> (std::path::PathBuf, String) {
    use std::io::Write;

    let archive = dir.join(format!("node-v{version}-win-x64.zip"));
    let file = std::fs::File::create(&archive).expect("create archive");
    let mut writer = zip::ZipWriter::new(file);
    let options = zip::write::SimpleFileOptions::default().unix_permissions(0o755);
    writer
        .start_file(format!("node-v{version}-win-x64/node.exe"), options)
        .expect("start exe");
    writer
        .write_all(format!("MZ {version}").as_bytes())
        .expect("write exe");
    writer.finish().expect("finish zip");

    let bytes = std::fs::read(&archive).expect("read archive");
    let digest = ring_sha256(&bytes);
    (archive, digest)
}

#[test]
fn runtime_install_accepts_a_zip_pack() {
    let home = tempfile::tempdir().expect("home");
    let work = tempfile::tempdir().expect("work");
    let (archive, sha) = runtime_zip_pack(work.path(), "24.21.0");

    dshr()
        .args([
            "--home",
            home.path().to_str().expect("utf8"),
            "runtime",
            "install",
            "node@24.21.0",
            "--from",
            archive.to_str().expect("utf8"),
            "--sha256",
            &sha,
            "--bin",
            "node.exe",
        ])
        .assert()
        .success()
        .stdout(predicate::str::contains("installed node@24.21.0"));

    let program = home.path().join("runtimes/node/24.21.0/node.exe");
    assert!(program.is_file(), "the zip pack's executable is unpacked");
    assert_eq!(
        std::fs::read(&program).expect("read program"),
        b"MZ 24.21.0"
    );
}

#[test]
fn runtime_install_rejects_a_wrong_sha256() {
    let home = tempfile::tempdir().expect("home");
    let work = tempfile::tempdir().expect("work");
    let (archive, _) = runtime_pack(work.path(), "22.11.0");

    dshr()
        .args([
            "--home",
            home.path().to_str().expect("utf8"),
            "runtime",
            "install",
            "node@22.11.0",
            "--from",
            archive.to_str().expect("utf8"),
            "--sha256",
            &"0".repeat(64),
        ])
        .assert()
        .code(2)
        .stderr(predicate::str::contains("sha256 mismatch"));
    assert!(
        !home.path().join("runtimes/node/22.11.0").exists(),
        "a rejected archive installs nothing"
    );
}

/// Every directory under `root` (missing roots yield nothing).
fn walk_dirs(root: &std::path::Path) -> Vec<std::path::PathBuf> {
    let mut out = Vec::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
                out.push(entry.path());
                stack.push(entry.path());
            }
        }
    }
    out
}

#[test]
fn plugin_npm_add_resolves_without_the_npm_binary() {
    let home = tempfile::tempdir().expect("home");
    // The registry is unreachable and the npm binary does not exist: reaching
    // the registry error proves the built-in resolver handles the spec.
    dshr()
        .args([
            "--home",
            home.path().to_str().expect("utf8"),
            "plugin",
            "npm",
            "add",
            "lodash",
        ])
        .env("DSHR_NPM_REGISTRY", "http://127.0.0.1:1")
        .env("DSHR_NPM", "/nonexistent/npm")
        .assert()
        .code(2)
        .stderr(predicate::str::contains("npm: cannot reach"));
    let packages = home.path().join("cordis/packages");
    let installed: Vec<_> = walk_dirs(&packages);
    assert!(
        installed.iter().all(|path| !path.ends_with("node_modules")),
        "a failed resolve installs no tree: {installed:?}"
    );
}

/// A route whose key variable exists only in this test, so the assertions
/// never depend on a real credential being present in the environment.
const TEST_ROUTE: &str = "test-gateway";
const TEST_KEY: &str = "DSHR_TEST_ROUTE_KEY";

fn write_test_gateway_home(dir: &std::path::Path) {
    std::fs::write(
        dir.join("config.yaml"),
        "model:\n  provider: test-gateway\n  name: test-model\n",
    )
    .expect("write config");
    std::fs::write(
        dir.join("models.yaml"),
        format!(
            "version: 1\nrevision: 0\nproviders:\n  {TEST_ROUTE}:\n    protocol: openai-chat\n    base_url: http://127.0.0.1:9/v1\n    api_key_env: {TEST_KEY}\n    retry:\n      max_retries: 0\n"
        ),
    )
    .expect("write models");
}

#[test]
fn run_names_the_missing_key_reference() {
    let dir = tempfile::tempdir().expect("tempdir");
    write_test_gateway_home(dir.path());

    // The fallbacks in the adapter chain are environment variables, so the
    // child gets a clean environment to make the assertion deterministic.
    dshr()
        .args(["--home", dir.path().to_str().expect("utf8"), "run", "hi"])
        .env_remove("OPENAI_API_KEY")
        .env_remove("ROUTERAI_API_KEY")
        .env_remove("DEEPSEEK_API_KEY")
        .env_remove("DSH_DEEPSEEK_TOKEN")
        // `dshr` runs `dotenvy::dotenv()`, so the child must not start in the
        // repository, whose `.env` would supply a real key.
        .current_dir(dir.path())
        .assert()
        .failure()
        .stderr(predicate::str::contains(format!(
            "set {TEST_KEY} in the environment or save it in Settings -> Models"
        )));
}

#[test]
fn run_reads_the_key_saved_in_the_home() {
    let dir = tempfile::tempdir().expect("tempdir");
    write_test_gateway_home(dir.path());
    std::fs::write(
        dir.path().join("credentials.json"),
        format!("{{\"version\":1,\"revision\":0,\"values\":{{\"{TEST_KEY}\":\"test-secret\"}}}}"),
    )
    .expect("write credentials");

    // No key in the environment: the document is the only source.
    let output = dshr()
        .args(["--home", dir.path().to_str().expect("utf8"), "run", "hi"])
        .env_remove("OPENAI_API_KEY")
        .env_remove("ROUTERAI_API_KEY")
        .env_remove("DEEPSEEK_API_KEY")
        .env_remove("DSH_DEEPSEEK_TOKEN")
        .current_dir(dir.path())
        .output()
        .expect("run assistant");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        !output.status.success(),
        "the profile endpoint is unreachable, so the run must fail"
    );
    assert!(
        !stderr.contains("MissingCredentials"),
        "the saved key must be used: {stderr}"
    );
    assert!(
        !stderr.contains(TEST_KEY),
        "the missing-key error must be gone: {stderr}"
    );
    assert!(
        stderr.contains("llm:"),
        "expected the request to fail past the key check: {stderr}"
    );
}

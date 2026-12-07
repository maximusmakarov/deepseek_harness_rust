//! End-to-end live apply: the real `dshr serve` process rebuilds its provider
//! after an API write and after an external `config.yaml` edit, without a
//! restart. The adapter is never called, so a dummy stored key is enough.

use std::io::Write;
use std::process::{Child, Command, Stdio};
use std::time::Duration;

use serde_json::{Value, json};
use tempfile::TempDir;

const TOKEN: &str = "live-reload-e2e";

fn free_port() -> u16 {
    let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).expect("bind probe");
    listener.local_addr().expect("probe addr").port()
}

fn seed(home: &TempDir) {
    std::fs::write(
        home.path().join("config.yaml"),
        "version: 1\nmodel:\n  provider: deepseek-official\n  name: first-model\n",
    )
    .expect("config");
    std::fs::write(
        home.path().join("credentials.json"),
        r#"{"version":1,"revision":1,"values":{"DEEPSEEK_API_KEY":"sk-e2e"}}"#,
    )
    .expect("credentials");
}

struct Server {
    child: Child,
    base: String,
    client: reqwest::Client,
}

impl Server {
    #[allow(clippy::zombie_processes)] // the wrapper's `stop` waits on it
    async fn start(home: &TempDir) -> Self {
        let port = free_port();
        let log = home.path().join("server.log");
        let stderr = std::fs::File::create(&log).expect("log");
        let mut child = Command::new(env!("CARGO_BIN_EXE_dshr"))
            .args([
                "--home",
                home.path().to_str().expect("utf8"),
                "serve",
                "--bind",
                "127.0.0.1",
                "--port",
                &port.to_string(),
                "--token",
                TOKEN,
            ])
            .current_dir(home.path())
            .env("DSHR_SETTINGS_POLL_MS", "50")
            .stdout(Stdio::null())
            .stderr(Stdio::from(stderr))
            .spawn()
            .expect("spawn serve");
        let base = format!("http://127.0.0.1:{port}");
        let client = reqwest::Client::new();
        for _ in 0..200 {
            if client
                .get(format!("{base}/v1/health"))
                .send()
                .await
                .is_ok_and(|response| response.status().is_success())
            {
                return Self {
                    child,
                    base,
                    client,
                };
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        let _ = child.kill();
        panic!(
            "server did not start:\n{}",
            std::fs::read_to_string(&log).unwrap_or_default()
        );
    }

    async fn model_config(&self) -> Value {
        self.client
            .get(format!("{}/v1/config/model", self.base))
            .bearer_auth(TOKEN)
            .send()
            .await
            .expect("model config")
            .json()
            .await
            .expect("json")
    }

    fn stop(mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[tokio::test]
async fn serve_applies_writes_and_external_edits_without_a_restart() {
    let home = tempfile::tempdir().expect("tempdir");
    seed(&home);
    let server = Server::start(&home).await;

    let initial = server.model_config().await;
    assert_eq!(initial["model"], "first-model", "{initial}");

    let answer: Value = server
        .client
        .post(format!("{}/v1/config/model", server.base))
        .bearer_auth(TOKEN)
        .json(&json!({"provider": "deepseek-official", "model": "second-model"}))
        .send()
        .await
        .expect("write")
        .json()
        .await
        .expect("json");
    assert_eq!(answer["applied"], true, "{answer}");
    assert_eq!(answer["restart_required"], false, "{answer}");
    assert_eq!(server.model_config().await["model"], "second-model");

    // An external edit (another editor, a script) is picked up by the poller.
    let mut file = std::fs::File::create(home.path().join("config.yaml")).expect("config");
    file.write_all(b"version: 1\nmodel:\n  provider: deepseek-official\n  name: external-model\n")
        .expect("write config");
    file.sync_all().expect("sync");
    drop(file);

    let mut current = server.model_config().await;
    for _ in 0..100 {
        if current["model"] == "external-model" {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
        current = server.model_config().await;
    }
    assert_eq!(current["model"], "external-model", "{current}");

    server.stop();
}

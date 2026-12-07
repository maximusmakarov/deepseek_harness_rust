//! Performance budget gate: ARCHITECTURE §20.
//!
//! Run with `cargo test -p dshr-perf --release -- --nocapture`. The gate fails
//! when a p95 measurement exceeds its budget by more than the 20 % regression
//! allowance; `DSHR_PERF_STRICT=1` compares against the budget exactly.

use std::time::{Duration, Instant};

use dshr_core::{SessionId, TurnId};
use dshr_llm::{ContentBlock, Usage};
use dshr_perf::{percentile, rss_kb, usage, within_budget};
use dshr_prompt::PromptContext;
use dshr_search::SessionSearchIndex;
use dshr_session::{SESSION_FORMAT_VERSION, SessionEvent};
use dshr_session_jsonl::SessionStore;

const PROMPT_BUDGET: Duration = Duration::from_millis(10);
/// Session-event append performs one fsync per event. Linux ext4/tmpfs stays
/// under 5 ms, but macOS APFS on a busy volume measures 4-8 ms p95 even when
/// idle (observed: p50 ~5.1 ms while every other budget passes with >10x
/// headroom), so the gate keeps a platform-specific ceiling: still tight enough
/// to catch a real 2x append regression, without failing on filesystem latency.
#[cfg(target_os = "macos")]
const APPEND_BUDGET: Duration = Duration::from_millis(10);
#[cfg(not(target_os = "macos"))]
const APPEND_BUDGET: Duration = Duration::from_millis(5);
const SEARCH_BUDGET: Duration = Duration::from_millis(100);
const LIST_WARM_BUDGET: Duration = Duration::from_millis(30);
const OPEN_BUDGET: Duration = Duration::from_millis(5);
const BATCH_BUDGET: Duration = Duration::from_millis(10);
const TURN_BUDGET: Duration = Duration::from_millis(50);
const MEMORY_BUDGET_MB: u64 = 200;

/// 100 tool names: the prompt section is the largest deterministic part of a
/// turn, and 100 tools is the documented budget scenario.
fn hundred_tools() -> Vec<String> {
    (0..100).map(|index| format!("tool_{index:03}")).collect()
}

fn prompt_context(
    cwd: &std::path::Path,
    home: &std::path::Path,
    tools: Vec<String>,
) -> PromptContext {
    PromptContext {
        cwd: cwd.to_path_buf(),
        home: home.to_path_buf(),
        provider: "deepseek-account".to_owned(),
        model: "deepseek-flash".to_owned(),
        date: "2026-11-14".to_owned(),
        tools,
        skills: vec![
            ("dsh-doc".to_owned(), "DeepSeek Harness docs".to_owned()),
            ("office".to_owned(), "Office documents".to_owned()),
        ],
    }
}

fn text_event(seq: u64, turn: &TurnId, body: String) -> SessionEvent {
    if seq.is_multiple_of(2) {
        SessionEvent::UserMessage {
            seq,
            at: "2026-11-14T00:00:00Z".to_owned(),
            turn: turn.clone(),
            content: vec![ContentBlock::text(body)],
        }
    } else {
        SessionEvent::AssistantMessage {
            seq,
            at: "2026-11-14T00:00:00Z".to_owned(),
            turn: turn.clone(),
            content: vec![ContentBlock::text(body)],
            usage: Usage::default(),
            stop_reason: None,
            latency_ms: None,
        }
    }
}

/// A session holding roughly 100k tokens (≈4 characters per token).
fn hundred_k_session(store: &SessionStore) -> dshr_session::Session {
    let mut session = store
        .create("deepseek-account", "deepseek-flash", "/workspace")
        .expect("create session");
    let turn = TurnId::new();
    // 2 000 messages × ~200 characters ≈ 400 000 characters ≈ 100k tokens at
    // the documented ~4 characters per token. Spreading the budget over many
    // events makes the per-event overhead visible instead of one huge string.
    for _ in 0..2_000_u64 {
        let body = "lorem ipsum dolor sit amet ".repeat(7);
        let event = text_event(session.next_seq(), &turn, body);
        store.append(&mut session, event).expect("append");
    }
    session
}

/// Writes raw header/JSONL sessions without fsync, so the listing budget does
/// not spend minutes creating its fixture.
fn synthetic_sessions(root: &std::path::Path, count: usize, events: usize) {
    std::fs::create_dir_all(root).expect("root");
    for _ in 0..count {
        let id = SessionId::new();
        let dir = root.join(id.as_str());
        std::fs::create_dir_all(&dir).expect("session dir");
        let header = serde_json::json!({
            "version": SESSION_FORMAT_VERSION,
            "id": id.as_str(),
            "created_at": "2026-11-14T00:00:00Z",
            "provider": "deepseek-account",
            "model": "deepseek-flash",
            "cwd": "/workspace",
        });
        std::fs::write(dir.join("header.json"), header.to_string()).expect("header");
        let turn = TurnId::new();
        let mut text = String::new();
        for seq in 1..=events as u64 {
            let event = text_event(seq, &turn, "synthetic session event body".repeat(4));
            text.push_str(&serde_json::to_string(&event).expect("event"));
            text.push('\n');
        }
        std::fs::write(dir.join("session.v1.jsonl"), text).expect("events");
    }
}

fn check(name: &str, samples: &mut [Duration], budget: Duration, failures: &mut Vec<String>) {
    let p95 = percentile(samples, 0.95);
    let min = percentile(samples, 0.0);
    let median = percentile(samples, 0.5);
    let ok = within_budget(p95, budget);
    println!(
        "{} {name:<38} p95={}  (min={min:?} p50={median:?})",
        if ok { "PASS" } else { "FAIL" },
        usage(p95, budget)
    );
    if !ok {
        failures.push(format!("{name}: p95 {p95:?} exceeds {budget:?}"));
    }
}

#[test]
fn perf_budgets_hold() {
    // Debug builds are 10-40x slower than release, so timings are meaningless.
    // The CI gate runs `cargo test -p dshr-perf --release`; a plain
    // `cargo test --workspace` must stay green and simply skip the budgets.
    if cfg!(debug_assertions) {
        println!("SKIP: perf budgets are measured in release (cargo test -p dshr-perf --release)");
        return;
    }
    let mut failures = Vec::new();

    // 1. Prompt assembly with 100 tools. Real directories are used because
    // `build` stats `AGENTS.md` along the cwd ancestry; synthetic paths such as
    // `/home` trigger autofs lookups on macOS and would measure the wrong thing.
    let layout = tempfile::tempdir().expect("tempdir");
    let cwd = layout.path().join("project");
    let home = layout.path().join("home");
    std::fs::create_dir_all(&cwd).expect("cwd");
    std::fs::create_dir_all(&home).expect("home");
    std::fs::write(
        home.join("AGENTS.md"),
        "# Global rules\nKeep diffs small.\n",
    )
    .expect("agents");
    let context = prompt_context(&cwd, &home, hundred_tools());
    let started = Instant::now();
    let prompt = dshr_prompt::build(&context);
    let first_prompt = started.elapsed();
    assert!(prompt.contains("tool_099"), "prompt lists every tool");
    let mut samples: Vec<Duration> = (0..200)
        .map(|_| {
            let started = Instant::now();
            let built = dshr_prompt::build(&context);
            std::hint::black_box(built.len());
            started.elapsed()
        })
        .collect();
    samples.push(first_prompt);
    check(
        "prompt build (100 tools)",
        &mut samples,
        PROMPT_BUDGET,
        &mut failures,
    );

    // 2. Journal append with fsync.
    let dir = tempfile::tempdir().expect("tempdir");
    let store = SessionStore::new(dir.path());
    let mut session = store
        .create("deepseek-account", "deepseek-flash", "/workspace")
        .expect("create session");
    let turn = TurnId::new();
    let mut samples = Vec::with_capacity(200);
    for _ in 0..200 {
        let event = text_event(session.next_seq(), &turn, "append sample".repeat(8));
        let started = Instant::now();
        store.append(&mut session, event).expect("append");
        samples.push(started.elapsed());
    }
    check(
        "event append (fsync on)",
        &mut samples,
        APPEND_BUDGET,
        &mut failures,
    );

    // 3. Metadata-only session listing over a large synthetic corpus.
    let list_dir = tempfile::tempdir().expect("tempdir");
    synthetic_sessions(list_dir.path(), 1_000, 50);
    let list_store = SessionStore::new(list_dir.path());
    let cold_started = Instant::now();
    let listed = list_store.list().expect("cold list");
    let cold = cold_started.elapsed();
    assert_eq!(listed.len(), 1_000, "cold list covers every session");
    assert!(cold < Duration::from_millis(500), "cold list took {cold:?}");
    let mut samples: Vec<Duration> = (0..20)
        .map(|_| {
            let started = Instant::now();
            let summaries = list_store.list().expect("warm list");
            std::hint::black_box(summaries.len());
            started.elapsed()
        })
        .collect();
    check(
        "session list warm (1000 sessions)",
        &mut samples,
        LIST_WARM_BUDGET,
        &mut failures,
    );

    // 4. Opening one long session stays sub-5ms.
    let open_dir = tempfile::tempdir().expect("tempdir");
    let open_store = SessionStore::new(open_dir.path());
    let long_session = hundred_k_session(&open_store);
    let open_id = long_session.header.id.as_str().to_owned();
    let mut samples: Vec<Duration> = (0..10)
        .map(|_| {
            let started = Instant::now();
            let opened = open_store.open(&open_id).expect("open");
            std::hint::black_box(opened.events.len());
            started.elapsed()
        })
        .collect();
    check(
        "session open (100k tokens)",
        &mut samples,
        OPEN_BUDGET,
        &mut failures,
    );

    // 5. Batched append writes eight events with one fsync.
    let batch_dir = tempfile::tempdir().expect("tempdir");
    let batch_store = SessionStore::new(batch_dir.path());
    let mut batch_session = batch_store
        .create("deepseek-account", "deepseek-flash", "/workspace")
        .expect("create");
    let turn = TurnId::new();
    let mut samples = Vec::with_capacity(20);
    for _ in 0..20 {
        let mut events = Vec::with_capacity(8);
        let base = batch_session.next_seq();
        for offset in 0..8 {
            events.push(SessionEvent::UserMessage {
                seq: base + offset,
                at: "2026-11-14T00:00:00Z".to_owned(),
                turn: turn.clone(),
                content: vec![ContentBlock::text("batched append sample")],
            });
        }
        let started = Instant::now();
        batch_store
            .append_batch(&mut batch_session, events)
            .expect("batch");
        samples.push(started.elapsed());
    }
    check(
        "event append batch (8 events)",
        &mut samples,
        BATCH_BUDGET,
        &mut failures,
    );

    // 6. Session search over 10k events.
    let search_dir = tempfile::tempdir().expect("tempdir");
    let search_store = SessionStore::new(search_dir.path());
    for session_index in 0..100 {
        let mut value = search_store
            .create("deepseek-account", "deepseek-flash", "/workspace")
            .expect("create session");
        let turn = TurnId::new();
        let _ = session_index;
        for event_index in 0..100 {
            let event = text_event(
                value.next_seq(),
                &turn,
                format!("session event {event_index} needle target"),
            );
            search_store.append(&mut value, event).expect("append");
        }
    }
    let mut index = SessionSearchIndex::open(search_dir.path()).expect("index");
    let indexed = index.rebuild(&search_store).expect("rebuild");
    assert_eq!(indexed, 10_000, "index covers 10k events");
    let mut samples = Vec::with_capacity(20);
    for _ in 0..20 {
        let started = Instant::now();
        let hits = index.search("needle target", 20).expect("search");
        assert!(!hits.is_empty(), "search finds indexed events");
        samples.push(started.elapsed());
    }
    check(
        "session search (10k events)",
        &mut samples,
        SEARCH_BUDGET,
        &mut failures,
    );

    // 7. Turn-context assembly without an LLM: derive messages + prompt.
    let session_dir = tempfile::tempdir().expect("tempdir");
    let session_store = SessionStore::new(session_dir.path());
    let before = rss_kb();
    let session = hundred_k_session(&session_store);
    let after = rss_kb();
    let mut samples = Vec::with_capacity(50);
    for _ in 0..50 {
        let started = Instant::now();
        let messages = session.derive_messages();
        std::hint::black_box(messages.len());
        let built = dshr_prompt::build(&context);
        std::hint::black_box(built.len());
        samples.push(started.elapsed());
    }
    check(
        "turn context (100k tokens, no LLM)",
        &mut samples,
        TURN_BUDGET,
        &mut failures,
    );

    // 8. Resident memory of the loaded 100k-token session.
    match (before, after) {
        (Some(before), Some(after)) => {
            let delta_mb = after.saturating_sub(before) / 1024;
            let ok = delta_mb < MEMORY_BUDGET_MB;
            println!(
                "{} {:<38} {delta_mb} MB / < {MEMORY_BUDGET_MB} MB",
                if ok { "PASS" } else { "FAIL" },
                "session memory (100k tokens)"
            );
            if !ok {
                failures.push(format!(
                    "session memory: {delta_mb} MB exceeds {MEMORY_BUDGET_MB} MB"
                ));
            }
        }
        _ => println!("SKIP session memory (100k tokens): ps unavailable on this host"),
    }

    assert!(
        failures.is_empty(),
        "performance budget regressions: {}",
        failures.join(" | ")
    );
}

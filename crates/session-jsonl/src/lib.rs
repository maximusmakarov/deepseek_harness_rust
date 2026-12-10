#![forbid(unsafe_code)]
//! Durable JSONL session store.
//!
//! Layout:
//!
//! ```text
//! <root>/<session-id>/
//!   header.json
//!   session.v1.jsonl
//! ```
//!
//! Appends are line-oriented and fsynced. On open, a torn trailing line is
//! truncated back to the last complete newline, so a `kill -9` during a write
//! cannot corrupt the log.

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use dshr_core::{DshrError, Result};
use dshr_llm::ContentBlock;
use dshr_session::{
    SESSION_FORMAT_VERSION, Session, SessionEvent, SessionHeader, SessionSummary, now_rfc3339,
};

const HEADER_FILE: &str = "header.json";
const EVENTS_FILE: &str = "session.v1.jsonl";
const SUMMARY_FILE: &str = "summary.json";
const SUMMARY_VERSION: u32 = 3;

#[cfg(test)]
std::thread_local! {
    static READ_EVENTS_CALLS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

#[cfg(test)]
fn read_events_calls() -> usize {
    READ_EVENTS_CALLS.with(std::cell::Cell::get)
}

#[cfg(test)]
fn reset_read_events_calls() {
    READ_EVENTS_CALLS.with(|calls| calls.set(0));
}

#[derive(Debug, Clone)]
pub struct SessionStore {
    root: PathBuf,
}

/// Cached turn/event counts for a session, keyed by the journal's length and
/// modification time. It lets `list` stay a header-only operation like the
/// upstream `stat`/`list` contract; a stale sidecar falls back to a full scan.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
struct SummaryCache {
    version: u32,
    created_at: String,
    provider: String,
    model: String,
    title: Option<String>,
    #[serde(default)]
    cwd: String,
    turns: usize,
    events: usize,
    last_seq: u64,
    journal_len: u64,
    journal_mtime_ns: u64,
    #[serde(default)]
    header_mtime_ns: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct SearchHit {
    pub session_id: String,
    pub seq: u64,
    pub kind: String,
    pub snippet: String,
}

impl SessionStore {
    #[must_use]
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    #[must_use]
    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn create(&self, provider: &str, model: &str, cwd: &str) -> Result<Session> {
        fs::create_dir_all(&self.root)?;
        let id = dshr_core::SessionId::new();
        let dir = self.root.join(id.as_str());
        fs::create_dir_all(&dir)?;

        let header = SessionHeader {
            version: SESSION_FORMAT_VERSION,
            id,
            created_at: now_rfc3339(),
            provider: provider.to_owned(),
            model: model.to_owned(),
            cwd: cwd.to_owned(),
            title: None,
            preset: None,
            access: None,
        };
        write_header(&dir, &header)?;
        OpenOptions::new()
            .create(true)
            .append(true)
            .open(dir.join(EVENTS_FILE))?;

        let mut session = Session::empty(header, dir);
        self.append(
            &mut session,
            SessionEvent::SessionCreated {
                seq: 1,
                at: now_rfc3339(),
                provider: provider.to_owned(),
                model: model.to_owned(),
                cwd: cwd.to_owned(),
            },
        )?;
        refresh_summary(&session.dir, &session);
        Ok(session)
    }

    pub fn open(&self, id: &str) -> Result<Session> {
        let dir = self.root.join(id);
        if !dir.is_dir() {
            return Err(DshrError::not_found(format!("session '{id}' not found")));
        }
        let header = read_header(&dir)?;
        if header.version != SESSION_FORMAT_VERSION {
            return Err(DshrError::config(format!(
                "unsupported session version {} (expected {SESSION_FORMAT_VERSION})",
                header.version
            )));
        }
        if header.id.as_str() != id {
            return Err(DshrError::config(format!(
                "session id mismatch: header '{}' vs directory '{id}'",
                header.id
            )));
        }
        let events = read_events(&dir.join(EVENTS_FILE), true)?;
        let session = Session {
            header,
            events,
            dir,
        };
        if !read_summary(&session.dir)
            .is_some_and(|summary| summary_is_fresh(&session.dir, &summary))
        {
            refresh_summary(&session.dir, &session);
        }
        Ok(session)
    }

    /// Removes a session directory after checking that its header matches the
    /// requested id. The caller refuses running sessions; this only owns the
    /// filesystem side.
    pub fn delete(&self, id: &str) -> Result<()> {
        if id.is_empty() || id.contains('/') || id.contains('\\') || id == "." || id == ".." {
            return Err(DshrError::not_found(format!("session '{id}' not found")));
        }
        let dir = self.root.join(id);
        if !dir.is_dir() {
            return Err(DshrError::not_found(format!("session '{id}' not found")));
        }
        let header = read_header(&dir)?;
        if header.id.as_str() != id {
            return Err(DshrError::config(format!(
                "session id mismatch: header '{}' vs directory '{id}'",
                header.id
            )));
        }
        std::fs::remove_dir_all(&dir)?;
        Ok(())
    }

    pub fn append(&self, session: &mut Session, event: SessionEvent) -> Result<()> {
        self.append_batch(session, vec![event])
    }

    /// Appends a contiguous batch of events with one `sync_data`.
    ///
    /// The agent batches the events produced by one step (assistant settlement
    /// plus tool results) and writes them together; previous turns stay
    /// durable, while a crash can lose at most the in-flight batch.
    pub fn append_batch(&self, session: &mut Session, events: Vec<SessionEvent>) -> Result<()> {
        if events.is_empty() {
            return Ok(());
        }
        let expected = session.next_seq();
        for (offset, event) in events.iter().enumerate() {
            let seq = expected + offset as u64;
            if event.seq() != seq {
                return Err(DshrError::invalid_input(format!(
                    "event seq {} does not follow {}",
                    event.seq(),
                    seq - 1
                )));
            }
        }

        let mut bytes = Vec::new();
        for event in &events {
            let line = serde_json::to_vec(event)
                .map_err(|err| DshrError::config(format!("serialize event: {err}")))?;
            bytes.extend_from_slice(&line);
            bytes.push(b'\n');
        }

        let _lock = JournalLock::acquire(&session.dir)?;
        let mut file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(session.dir.join(EVENTS_FILE))?;
        file.write_all(&bytes)?;
        file.sync_data()?;

        let closes_turn = events
            .iter()
            .any(|event| matches!(event, SessionEvent::TurnEnd { .. }));
        session.events.extend(events);
        if closes_turn {
            refresh_summary(&session.dir, session);
        }
        Ok(())
    }

    pub fn list(&self) -> Result<Vec<SessionSummary>> {
        if !self.root.is_dir() {
            return Ok(Vec::new());
        }
        let mut summaries = Vec::new();
        for entry in fs::read_dir(&self.root)? {
            let entry = entry?;
            if !entry.file_type()?.is_dir() {
                continue;
            }
            let dir = entry.path();
            if !dir.join(HEADER_FILE).is_file() {
                continue;
            }
            // Warm path reads only the sidecar; the header and journal are
            // touched only when it is absent or stale.
            if let Some(summary) = read_summary(&dir)
                && summary_is_fresh(&dir, &summary)
            {
                let id = dir
                    .file_name()
                    .map(|name| name.to_string_lossy().into_owned())
                    .unwrap_or_default();
                let Ok(id) = id.parse() else {
                    continue;
                };
                summaries.push(SessionSummary {
                    id,
                    created_at: summary.created_at,
                    provider: summary.provider,
                    model: summary.model,
                    title: summary.title,
                    cwd: summary.cwd,
                    turns: summary.turns,
                    events: summary.events,
                });
                continue;
            }
            let Ok(header) = read_header(&dir) else {
                continue;
            };
            let events = read_events(&dir.join(EVENTS_FILE), false).unwrap_or_default();
            let session = Session {
                header,
                events,
                dir,
            };
            refresh_summary(&session.dir, &session);
            summaries.push(session.summary());
        }
        summaries.sort_by(|left, right| right.created_at.cmp(&left.created_at));
        Ok(summaries)
    }

    pub fn set_title(&self, id: &str, title: &str) -> Result<Session> {
        let mut session = self.open(id)?;
        session.header.title = Some(title.to_owned());
        write_header(&session.dir, &session.header)?;
        refresh_summary(&session.dir, &session);
        Ok(session)
    }

    /// Persists the session's mode/access choice beside the event log.
    pub fn set_permission(
        &self,
        id: &str,
        preset: Option<&str>,
        access: Option<&str>,
    ) -> Result<Session> {
        let mut session = self.open(id)?;
        session.header.preset = preset.map(str::to_owned);
        session.header.access = access.map(str::to_owned);
        write_header(&session.dir, &session.header)?;
        refresh_summary(&session.dir, &session);
        Ok(session)
    }

    /// Creates a new session from the events of `id` up to `at_seq` (inclusive).
    pub fn fork(&self, id: &str, at_seq: Option<u64>) -> Result<Session> {
        let source = self.open(id)?;
        let cutoff = at_seq.unwrap_or(u64::MAX);
        let selected: Vec<SessionEvent> = source
            .events
            .iter()
            .filter(|event| event.seq() <= cutoff)
            .cloned()
            .collect();
        if selected.is_empty() {
            return Err(DshrError::invalid_input("nothing to fork at this point"));
        }

        let new_id = dshr_core::SessionId::new();
        let dir = self.root.join(new_id.as_str());
        fs::create_dir_all(&dir)?;

        let mut events = Vec::with_capacity(selected.len());
        for (index, event) in selected.into_iter().enumerate() {
            let mut value = serde_json::to_value(&event)
                .map_err(|error| DshrError::config(format!("serialize event: {error}")))?;
            value["seq"] = serde_json::json!(index as u64 + 1);
            events.push(
                serde_json::from_value(value)
                    .map_err(|error| DshrError::config(format!("rebuild event: {error}")))?,
            );
        }

        let header = SessionHeader {
            version: SESSION_FORMAT_VERSION,
            id: new_id,
            created_at: now_rfc3339(),
            provider: source.header.provider.clone(),
            model: source.header.model.clone(),
            cwd: source.header.cwd.clone(),
            title: source.header.title.clone(),
            preset: source.header.preset.clone(),
            access: source.header.access.clone(),
        };
        write_header(&dir, &header)?;
        write_events(&dir.join(EVENTS_FILE), &events)?;
        let session = Session {
            header,
            events,
            dir,
        };
        refresh_summary(&session.dir, &session);
        Ok(session)
    }

    /// Keeps only the first `keep_turns` turns; the previous log is backed up.
    pub fn rewind(&self, id: &str, keep_turns: usize) -> Result<Session> {
        let session = self.open(id)?;
        let boundary = session
            .events
            .iter()
            .filter_map(|event| match event {
                SessionEvent::TurnStart { seq, .. } => Some(*seq),
                _ => None,
            })
            .nth(keep_turns);
        let kept: Vec<SessionEvent> = match boundary {
            Some(seq) => session
                .events
                .iter()
                .filter(|event| event.seq() < seq)
                .cloned()
                .collect(),
            None => session.events.clone(),
        };

        let path = session.dir.join(EVENTS_FILE);
        if path.exists() {
            fs::copy(&path, path.with_extension("jsonl.bak"))?;
        }
        write_events(&path, &kept)?;
        self.open(id)
    }

    pub fn search(&self, query: &str, limit: usize) -> Result<Vec<SearchHit>> {
        let needle = query.to_lowercase();
        if needle.is_empty() {
            return Ok(Vec::new());
        }
        let mut hits = Vec::new();
        for summary in self.list()? {
            let Ok(session) = self.open(summary.id.as_str()) else {
                continue;
            };
            for event in &session.events {
                let text = event_text(event);
                if text.is_empty() {
                    continue;
                }
                let lower = text.to_lowercase();
                if let Some(position) = lower.find(&needle) {
                    let chars: Vec<char> = text.chars().collect();
                    let position_chars = text[..position].chars().count();
                    let start = position_chars.saturating_sub(40);
                    let end = (position_chars + needle.chars().count() + 40).min(chars.len());
                    hits.push(SearchHit {
                        session_id: session.header.id.to_string(),
                        seq: event.seq(),
                        kind: event.kind().to_owned(),
                        snippet: chars[start..end]
                            .iter()
                            .collect::<String>()
                            .replace('\n', " "),
                    });
                    if hits.len() >= limit {
                        return Ok(hits);
                    }
                }
            }
        }
        Ok(hits)
    }

    pub fn export_json(&self, session: &Session) -> Result<String> {
        #[derive(serde::Serialize)]
        struct Export<'a> {
            header: &'a SessionHeader,
            events: &'a [SessionEvent],
        }
        serde_json::to_string_pretty(&Export {
            header: &session.header,
            events: &session.events,
        })
        .map_err(|err| DshrError::config(format!("serialize session: {err}")))
    }

    pub fn export_markdown(&self, session: &Session) -> Result<String> {
        self.export_markdown_with(session, &MarkdownLabels::default())
    }

    pub fn export_markdown_with(
        &self,
        session: &Session,
        labels: &MarkdownLabels,
    ) -> Result<String> {
        let mut out = String::new();
        out.push_str(&format!(
            "# {} {}\n\n- {}: {}\n- {}: {}\n- {}: {}\n- {}: {}\n\n",
            labels.session,
            session.header.id,
            labels.created,
            session.header.created_at,
            labels.provider,
            session.header.provider,
            labels.model,
            session.header.model,
            labels.cwd,
            session.header.cwd
        ));
        for event in &session.events {
            match event {
                SessionEvent::UserMessage { content, .. } => {
                    out.push_str(&format!("## {}\n\n", labels.user));
                    out.push_str(&render_blocks(content, labels));
                    out.push_str("\n\n");
                }
                SessionEvent::AssistantMessage { content, .. } => {
                    out.push_str(&format!("## {}\n\n", labels.assistant));
                    out.push_str(&render_blocks(content, labels));
                    out.push_str("\n\n");
                }
                _ => {}
            }
        }
        Ok(out)
    }
}

fn file_mtime_ns(path: &Path) -> Option<u64> {
    let modified = fs::metadata(path).ok()?.modified().ok()?;
    let nanos = modified.duration_since(UNIX_EPOCH).ok()?.as_nanos();
    Some(u64::try_from(nanos).unwrap_or(u64::MAX))
}

fn journal_metadata(dir: &Path) -> Option<(u64, u64)> {
    let metadata = fs::metadata(dir.join(EVENTS_FILE)).ok()?;
    let mtime = file_mtime_ns(&dir.join(EVENTS_FILE))?;
    Some((metadata.len(), mtime))
}

fn read_summary(dir: &Path) -> Option<SummaryCache> {
    let text = fs::read_to_string(dir.join(SUMMARY_FILE)).ok()?;
    let summary: SummaryCache = serde_json::from_str(&text).ok()?;
    (summary.version == SUMMARY_VERSION).then_some(summary)
}

fn summary_is_fresh(dir: &Path, summary: &SummaryCache) -> bool {
    journal_metadata(dir).is_some_and(|(len, mtime)| {
        summary.journal_len == len
            && summary.journal_mtime_ns == mtime
            && summary.header_mtime_ns != 0
            && file_mtime_ns(&dir.join(HEADER_FILE)) == Some(summary.header_mtime_ns)
    })
}

/// Writes the counts sidecar after the journal it describes; best-effort, so a
/// cache failure never fails the durable event append.
fn refresh_summary(dir: &Path, session: &Session) {
    let Some((journal_len, journal_mtime_ns)) = journal_metadata(dir) else {
        return;
    };
    let Some(header_mtime_ns) = file_mtime_ns(&dir.join(HEADER_FILE)) else {
        return;
    };
    let summary = SummaryCache {
        version: SUMMARY_VERSION,
        created_at: session.header.created_at.clone(),
        provider: session.header.provider.clone(),
        model: session.header.model.clone(),
        title: session.header.title.clone(),
        cwd: session.header.cwd.clone(),
        turns: session.turn_count(),
        events: session.events.len(),
        last_seq: session.events.last().map_or(0, SessionEvent::seq),
        journal_len,
        journal_mtime_ns,
        header_mtime_ns,
    };
    let Ok(text) = serde_json::to_vec(&summary) else {
        return;
    };
    let path = dir.join(SUMMARY_FILE);
    let temporary = dir.join("summary.json.tmp");
    if fs::write(&temporary, text).is_ok() {
        let _ = fs::rename(&temporary, &path);
    }
}

fn write_events(path: &Path, events: &[SessionEvent]) -> Result<()> {
    let temporary = path.with_extension("jsonl.tmp");
    let mut text = String::new();
    for event in events {
        let line = serde_json::to_string(event)
            .map_err(|error| DshrError::config(format!("serialize event: {error}")))?;
        text.push_str(&line);
        text.push('\n');
    }
    fs::write(&temporary, text)?;
    fs::rename(&temporary, path)?;
    Ok(())
}

pub fn event_text(event: &SessionEvent) -> String {
    match event {
        SessionEvent::UserMessage { content, .. }
        | SessionEvent::AssistantMessage { content, .. } => content
            .iter()
            .filter_map(|block| match block {
                ContentBlock::Text { text } => Some(text.as_str()),
                ContentBlock::Thinking { text } => Some(text.as_str()),
                _ => None,
            })
            .collect::<Vec<_>>()
            .join(" "),
        SessionEvent::ToolResult { content, .. } => content.clone(),
        SessionEvent::Compaction { summary, .. } => summary.clone(),
        _ => String::new(),
    }
}

/// Cross-process writer lock: the server, the CLI and cron must not interleave
/// batches into one journal (that duplicates `seq` and can corrupt a line). A
/// lock left by a crashed writer is broken once it is older than a minute.
#[derive(Debug)]
struct JournalLock {
    path: PathBuf,
}

impl JournalLock {
    fn acquire(dir: &Path) -> Result<Self> {
        let path = dir.join("journal.lock");
        for _ in 0..2 {
            match OpenOptions::new().write(true).create_new(true).open(&path) {
                Ok(mut file) => {
                    let _ = writeln!(file, "{}", std::process::id());
                    return Ok(Self { path });
                }
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
                    let stale = fs::metadata(&path)
                        .and_then(|meta| meta.modified())
                        .ok()
                        .and_then(|modified| modified.elapsed().ok())
                        .is_some_and(|age| age >= std::time::Duration::from_secs(60));
                    if stale {
                        let _ = fs::remove_file(&path);
                        continue;
                    }
                    return Err(DshrError::config(format!(
                        "session journal is locked by another process ({})",
                        path.display()
                    )));
                }
                Err(error) => return Err(error.into()),
            }
        }
        Err(DshrError::config("session journal lock contention"))
    }
}

impl Drop for JournalLock {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}

fn write_header(dir: &Path, header: &SessionHeader) -> Result<()> {
    let path = dir.join(HEADER_FILE);
    let temporary = dir.join("header.json.tmp");
    let text = serde_json::to_string_pretty(header)
        .map_err(|err| DshrError::config(format!("serialize header: {err}")))?;
    fs::write(&temporary, text)?;
    fs::rename(&temporary, &path)?;
    Ok(())
}

fn read_header(dir: &Path) -> Result<SessionHeader> {
    let path = dir.join(HEADER_FILE);
    let text = fs::read_to_string(&path)?;
    serde_json::from_str(&text)
        .map_err(|err| DshrError::config(format!("invalid header {}: {err}", path.display())))
}

/// Reads the journal. `repair` truncates a torn final line, which is only safe
/// for a session the caller is about to write; a read-only archive (or a
/// concurrent reader) must not mutate the file, so it passes `false` and simply
/// ignores the incomplete tail. A failed repair is never fatal.
fn read_events(path: &Path, repair: bool) -> Result<Vec<SessionEvent>> {
    #[cfg(test)]
    READ_EVENTS_CALLS.with(|calls| calls.set(calls.get() + 1));
    let bytes = fs::read(path)?;
    let valid_len = bytes
        .iter()
        .rposition(|byte| *byte == b'\n')
        .map_or(0, |position| position + 1);

    if repair
        && valid_len < bytes.len()
        && let Ok(file) = OpenOptions::new().write(true).open(path)
    {
        let _ = file.set_len(valid_len as u64);
        let _ = file.sync_data();
    }

    let text = String::from_utf8_lossy(&bytes[..valid_len]);
    let mut events = Vec::new();
    let mut expected = 1;
    for (index, line) in text.lines().enumerate() {
        if line.trim().is_empty() {
            continue;
        }
        let event: SessionEvent = serde_json::from_str(line).map_err(|err| {
            DshrError::config(format!(
                "invalid event at {}:{}: {err}",
                path.display(),
                index + 1
            ))
        })?;
        if event.seq() != expected {
            return Err(DshrError::config(format!(
                "event sequence gap at {}:{}: expected {expected}, got {}",
                path.display(),
                index + 1,
                event.seq()
            )));
        }
        expected += 1;
        events.push(event);
    }
    Ok(events)
}

/// Human-readable labels for Markdown export.
#[derive(Debug, Clone)]
pub struct MarkdownLabels {
    pub session: &'static str,
    pub created: &'static str,
    pub provider: &'static str,
    pub model: &'static str,
    pub cwd: &'static str,
    pub user: &'static str,
    pub assistant: &'static str,
    pub thinking: &'static str,
    pub result: &'static str,
    pub image: &'static str,
    pub audio: &'static str,
}

impl Default for MarkdownLabels {
    fn default() -> Self {
        Self {
            session: "Session",
            created: "created",
            provider: "provider",
            model: "model",
            cwd: "cwd",
            user: "User",
            assistant: "Assistant",
            thinking: "thinking",
            result: "result",
            image: "image",
            audio: "audio",
        }
    }
}

fn render_blocks(blocks: &[ContentBlock], labels: &MarkdownLabels) -> String {
    let mut out = String::new();
    for block in blocks {
        match block {
            ContentBlock::Text { text } => out.push_str(text),
            ContentBlock::Thinking { text } => {
                out.push_str(&format!(
                    "<details><summary>{}</summary>\n\n",
                    labels.thinking
                ));
                out.push_str(text);
                out.push_str("\n\n</details>\n");
            }
            ContentBlock::ToolUse { name, input, .. } => {
                out.push_str(&format!("`{name}` → `{input}`\n"));
            }
            ContentBlock::ToolResult { content, .. } => {
                out.push_str(&format!("{}: {content}\n", labels.result));
            }
            ContentBlock::Image { .. } => {
                out.push_str(&format!("[{}]\n", labels.image));
            }
            ContentBlock::Audio { .. } => {
                out.push_str(&format!("[{}]\n", labels.audio));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use dshr_core::TurnId;
    use dshr_llm::{Message, Role, StopReason, Usage};

    fn create(store: &SessionStore) -> Session {
        store
            .create("deepseek-account", "deepseek-flash", "/tmp/project")
            .expect("create")
    }

    fn round_trip(store: &SessionStore, session: &mut Session) {
        let turn = TurnId::new();
        let at = now_rfc3339();
        let events = vec![
            SessionEvent::TurnStart {
                seq: session.next_seq(),
                at: at.clone(),
                turn: turn.clone(),
            },
            SessionEvent::UserMessage {
                seq: session.next_seq() + 1,
                at: at.clone(),
                turn: turn.clone(),
                content: vec![ContentBlock::text("hi")],
            },
            SessionEvent::AssistantMessage {
                seq: session.next_seq() + 2,
                at: at.clone(),
                turn: turn.clone(),
                content: vec![ContentBlock::text("hello")],
                usage: Usage {
                    input_tokens: 3,
                    output_tokens: 1,
                    ..Usage::default()
                },
                stop_reason: Some(StopReason::EndTurn),
                latency_ms: None,
            },
            SessionEvent::TurnEnd {
                seq: session.next_seq() + 3,
                at,
                turn,
                reason: dshr_session::TurnEndReason::Completed,
            },
        ];
        for event in events {
            store.append(session, event).expect("append");
        }
    }

    #[test]
    fn create_append_and_reopen() {
        let dir = tempfile::tempdir().expect("tempdir");
        let store = SessionStore::new(dir.path());
        let mut session = create(&store);
        round_trip(&store, &mut session);

        let reopened = store.open(session.header.id.as_str()).expect("open");
        assert_eq!(reopened.events.len(), session.events.len());
        let messages = reopened.derive_messages();
        assert_eq!(messages.len(), 2);
        assert_eq!(messages[0].role, Role::User);
        assert_eq!(
            messages[1],
            Message {
                role: Role::Assistant,
                content: vec![ContentBlock::text("hello")],
            }
        );
        assert_eq!(reopened.summary().turns, 1);
    }

    #[test]
    fn repairs_torn_tail() {
        let dir = tempfile::tempdir().expect("tempdir");
        let store = SessionStore::new(dir.path());
        let mut session = create(&store);
        round_trip(&store, &mut session);

        let path = session.dir.join(EVENTS_FILE);
        let mut file = OpenOptions::new().append(true).open(&path).expect("open");
        file.write_all(b"{\"type\":\"turn_start\"")
            .expect("write torn");

        let reopened = store.open(session.header.id.as_str()).expect("open");
        assert_eq!(reopened.events.len(), session.events.len());
        let text = fs::read_to_string(&path).expect("read");
        assert!(text.ends_with('\n'));
        assert_eq!(text.lines().count(), 5);
    }

    #[test]
    fn concurrent_writers_are_locked_out() {
        let dir = tempfile::tempdir().expect("tempdir");
        let store = SessionStore::new(dir.path());
        let session = create(&store);
        let lock = JournalLock::acquire(&session.dir).expect("first writer");
        let error = JournalLock::acquire(&session.dir).expect_err("second writer");
        assert!(
            error.to_string().contains("locked by another process"),
            "{error}"
        );
        drop(lock);
        JournalLock::acquire(&session.dir).expect("lock released");
    }

    #[test]
    fn a_read_only_reader_does_not_repair_the_tail() {
        let dir = tempfile::tempdir().expect("tempdir");
        let store = SessionStore::new(dir.path());
        let mut session = create(&store);
        round_trip(&store, &mut session);
        let path = session.dir.join(EVENTS_FILE);
        let mut file = OpenOptions::new().append(true).open(&path).expect("open");
        file.write_all(b"{\"type\":\"turn_start\"")
            .expect("write torn");
        let torn_len = fs::metadata(&path).expect("metadata").len();

        let events = read_events(&path, false).expect("read without repair");
        assert_eq!(events.len(), session.events.len());
        assert_eq!(
            fs::metadata(&path).expect("metadata").len(),
            torn_len,
            "a read must not truncate the journal"
        );
    }

    #[test]
    fn lists_sessions() {
        let dir = tempfile::tempdir().expect("tempdir");
        let store = SessionStore::new(dir.path());
        let session = create(&store);
        let summaries = store.list().expect("list");
        assert_eq!(summaries.len(), 1);
        assert_eq!(summaries[0].id, session.header.id);
    }

    #[test]
    fn a_fresh_sidecar_keeps_list_metadata_only() {
        let dir = tempfile::tempdir().expect("tempdir");
        let store = SessionStore::new(dir.path());
        let mut session = create(&store);
        round_trip(&store, &mut session);
        reset_read_events_calls();

        let summaries = store.list().expect("list");
        assert_eq!(summaries[0].turns, 1);
        assert_eq!(
            read_events_calls(),
            0,
            "a fresh sidecar must not read the journal"
        );

        // An event written without a TurnEnd (as an older binary or a crash
        // would) makes the sidecar stale; list falls back once and rewrites it.
        let turn = TurnId::new();
        let seq = session.next_seq();
        store
            .append(
                &mut session,
                SessionEvent::AssistantMessage {
                    seq,
                    at: now_rfc3339(),
                    turn,
                    content: vec![ContentBlock::text("partial")],
                    usage: Usage::default(),
                    stop_reason: None,
                    latency_ms: None,
                },
            )
            .expect("append");
        reset_read_events_calls();
        let summaries = store.list().expect("list");
        assert_eq!(summaries[0].events, session.events.len());
        assert!(
            read_events_calls() >= 1,
            "a stale sidecar must scan the journal"
        );
    }

    #[test]
    fn opening_heals_a_missing_sidecar() {
        let dir = tempfile::tempdir().expect("tempdir");
        let store = SessionStore::new(dir.path());
        let mut session = create(&store);
        round_trip(&store, &mut session);
        fs::remove_file(session.dir.join(SUMMARY_FILE)).expect("remove summary");

        let reopened = store.open(session.header.id.as_str()).expect("open");
        assert!(session.dir.join(SUMMARY_FILE).is_file());
        assert_eq!(reopened.summary().turns, 1);
        reset_read_events_calls();
        let summaries = store.list().expect("list");
        assert_eq!(summaries[0].events, reopened.events.len());
        assert_eq!(read_events_calls(), 0);
    }

    #[test]
    fn exports_markdown() {
        let dir = tempfile::tempdir().expect("tempdir");
        let store = SessionStore::new(dir.path());
        let mut session = create(&store);
        round_trip(&store, &mut session);
        let markdown = store.export_markdown(&session).expect("export");
        assert!(markdown.contains("## User"));
        assert!(markdown.contains("hi"));
        assert!(markdown.contains("## Assistant"));
    }

    #[test]
    fn exports_markdown_with_labels() {
        let dir = tempfile::tempdir().expect("tempdir");
        let store = SessionStore::new(dir.path());
        let mut session = create(&store);
        round_trip(&store, &mut session);
        let labels = MarkdownLabels {
            session: "Сессия",
            created: "создана",
            user: "Пользователь",
            assistant: "Ассистент",
            ..MarkdownLabels::default()
        };
        let markdown = store
            .export_markdown_with(&session, &labels)
            .expect("export");
        assert!(markdown.contains("# Сессия"), "{markdown}");
        assert!(markdown.contains("создана:"), "{markdown}");
        assert!(markdown.contains("## Пользователь"), "{markdown}");
    }

    #[test]
    fn forks_at_a_sequence() {
        let dir = tempfile::tempdir().expect("tempdir");
        let store = SessionStore::new(dir.path());
        let mut session = create(&store);
        round_trip(&store, &mut session);

        let fork = store
            .fork(session.header.id.as_str(), Some(5))
            .expect("fork");
        assert_ne!(fork.header.id, session.header.id);
        assert_eq!(fork.events.len(), 5);
        assert!(fork.events.iter().map(SessionEvent::seq).eq(1..=5));
        assert_eq!(fork.derive_messages().len(), 2);
    }

    #[test]
    fn rewinds_to_keep_turns() {
        let dir = tempfile::tempdir().expect("tempdir");
        let store = SessionStore::new(dir.path());
        let mut session = create(&store);
        round_trip(&store, &mut session);
        round_trip(&store, &mut session);

        let rewound = store.rewind(session.header.id.as_str(), 1).expect("rewind");
        assert_eq!(rewound.summary().turns, 1);
        assert_eq!(rewound.derive_messages().len(), 2);
        assert!(
            session
                .dir
                .join(EVENTS_FILE)
                .with_extension("jsonl.bak")
                .exists()
        );
    }

    #[test]
    fn searches_text_and_sets_title() {
        let dir = tempfile::tempdir().expect("tempdir");
        let store = SessionStore::new(dir.path());
        let mut session = create(&store);
        round_trip(&store, &mut session);

        let hits = store.search("hello", 10).expect("search");
        assert_eq!(hits.len(), 1);
        assert!(hits[0].snippet.contains("hello"));

        let titled = store
            .set_title(session.header.id.as_str(), "demo")
            .expect("title");
        assert_eq!(titled.header.title.as_deref(), Some("demo"));
        let reopened = store.open(session.header.id.as_str()).expect("open");
        assert_eq!(reopened.header.title.as_deref(), Some("demo"));
    }

    #[test]
    fn rejects_sequence_gaps() {
        let dir = tempfile::tempdir().expect("tempdir");
        let store = SessionStore::new(dir.path());
        let mut session = create(&store);
        let event = SessionEvent::TurnStart {
            seq: 5,
            at: now_rfc3339(),
            turn: TurnId::new(),
        };
        let error = store.append(&mut session, event).expect_err("gap");
        assert_eq!(error.code(), "invalid_input");
    }
}

#![forbid(unsafe_code)]
//! SQLite FTS5 index over session events.
//!
//! Opt-in: the default `sessions search` remains a scan until the benchmark
//! gate in ADR-016 is exceeded. `sessions reindex` builds this index.

use std::path::{Path, PathBuf};

use dshr_core::DshrError;
use dshr_session_jsonl::{SearchHit, SessionStore, event_text};
use rusqlite::{Connection, params};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum SearchError {
    #[error("search index I/O: {0}")]
    Io(String),

    #[error("search index: {0}")]
    Sqlite(String),
}

impl From<DshrError> for SearchError {
    fn from(error: DshrError) -> Self {
        Self::Io(error.to_string())
    }
}

impl From<rusqlite::Error> for SearchError {
    fn from(error: rusqlite::Error) -> Self {
        Self::Sqlite(error.to_string())
    }
}

pub struct SessionSearchIndex {
    connection: Connection,
}

impl SessionSearchIndex {
    pub fn open(root: impl AsRef<Path>) -> Result<Self, SearchError> {
        let root = root.as_ref();
        std::fs::create_dir_all(root).map_err(|error| SearchError::Io(error.to_string()))?;
        let path = root.join("search.sqlite");
        let connection =
            Connection::open(&path).map_err(|error| SearchError::Sqlite(error.to_string()))?;
        connection
            .execute_batch(
                "CREATE VIRTUAL TABLE IF NOT EXISTS search USING fts5(
                    session_id UNINDEXED,
                    seq UNINDEXED,
                    kind UNINDEXED,
                    text,
                    tokenize='trigram'
                );",
            )
            .map_err(|error| SearchError::Sqlite(error.to_string()))?;
        Ok(Self { connection })
    }

    pub fn rebuild(&mut self, store: &SessionStore) -> Result<usize, SearchError> {
        let transaction = self.connection.transaction()?;
        transaction.execute("DELETE FROM search", [])?;
        let mut indexed = 0;
        for summary in store.list()? {
            let Ok(session) = store.open(summary.id.as_str()) else {
                continue;
            };
            for event in &session.events {
                let text = event_text(event);
                if text.trim().is_empty() {
                    continue;
                }
                transaction.execute(
                    "INSERT INTO search (session_id, seq, kind, text) VALUES (?1, ?2, ?3, ?4)",
                    params![
                        session.header.id.as_str(),
                        event.seq() as i64,
                        event.kind(),
                        text
                    ],
                )?;
                indexed += 1;
            }
        }
        transaction.commit()?;
        Ok(indexed)
    }

    pub fn search(&self, query: &str, limit: usize) -> Result<Vec<SearchHit>, SearchError> {
        if query.chars().count() < 3 {
            return Ok(Vec::new());
        }
        let phrase = format!("\"{}\"", query.replace('"', "\"\""));
        let mut statement = self.connection.prepare(
            "SELECT session_id, seq, kind, snippet(search, 3, '', '', '…', 16)
             FROM search WHERE search MATCH ?1 ORDER BY rank LIMIT ?2",
        )?;
        let rows = statement.query_map(params![phrase, limit as i64], |row| {
            Ok(SearchHit {
                session_id: row.get::<_, String>(0)?,
                seq: row.get::<_, i64>(1)? as u64,
                kind: row.get::<_, String>(2)?,
                snippet: row.get::<_, String>(3)?.replace('\n', " "),
            })
        })?;
        let mut hits = Vec::new();
        for row in rows {
            hits.push(row?);
        }
        Ok(hits)
    }

    #[must_use]
    pub fn exists(root: impl AsRef<Path>) -> bool {
        root.as_ref().join("search.sqlite").is_file()
    }

    #[must_use]
    pub fn path(root: impl AsRef<Path>) -> PathBuf {
        root.as_ref().join("search.sqlite")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dshr_core::TurnId;
    use dshr_llm::ContentBlock;
    use dshr_session::{Session, SessionEvent};
    use dshr_session_jsonl::SessionStore;

    fn append_text(store: &SessionStore, session: &mut Session, text: &str) -> u64 {
        let seq = session.next_seq();
        store
            .append(
                session,
                SessionEvent::UserMessage {
                    seq,
                    at: "2026-01-01T00:00:00Z".into(),
                    turn: TurnId::new(),
                    content: vec![ContentBlock::text(text)],
                },
            )
            .expect("append message");
        seq
    }

    fn new_session(store: &SessionStore) -> Session {
        store
            .create("test", "model", "/tmp")
            .expect("create session")
    }

    #[test]
    fn open_creates_the_index_directory_and_reports_its_path() {
        let dir = tempfile::tempdir().expect("tempdir");
        let root = dir.path().join("nested/index");
        assert!(!SessionSearchIndex::exists(&root));
        assert_eq!(SessionSearchIndex::path(&root), root.join("search.sqlite"));

        let index = SessionSearchIndex::open(&root).expect("open");
        assert!(SessionSearchIndex::exists(&root));
        assert!(SessionSearchIndex::path(&root).is_file());
        drop(index);
    }

    #[test]
    fn queries_shorter_than_three_characters_are_ignored() {
        let dir = tempfile::tempdir().expect("tempdir");
        let index = SessionSearchIndex::open(dir.path()).expect("open");
        for query in ["", "a", "ab", "éé"] {
            assert!(
                index.search(query, 10).expect("short query").is_empty(),
                "{query}"
            );
        }
    }

    #[test]
    fn rebuild_indexes_non_empty_event_text_and_search_finds_phrases() {
        let dir = tempfile::tempdir().expect("tempdir");
        let store = SessionStore::new(dir.path().join("sessions"));
        let mut session = new_session(&store);
        let needle_seq = append_text(&store, &mut session, "the needle target is here");
        append_text(&store, &mut session, "unrelated text");

        let mut index = SessionSearchIndex::open(dir.path().join("index")).expect("open");
        assert_eq!(index.rebuild(&store).expect("rebuild"), 2);

        let hits = index.search("needle target", 10).expect("search");
        assert_eq!(hits.len(), 1, "{hits:?}");
        assert_eq!(hits[0].session_id, session.header.id.as_str());
        assert_eq!(hits[0].seq, needle_seq);
        assert_eq!(hits[0].kind, "user_message");
        assert!(hits[0].snippet.contains("needle"), "{}", hits[0].snippet);
    }

    #[test]
    fn rebuild_replaces_previous_index_contents() {
        let dir = tempfile::tempdir().expect("tempdir");
        let store_a = SessionStore::new(dir.path().join("a"));
        let mut session_a = new_session(&store_a);
        append_text(&store_a, &mut session_a, "alpha needle content");

        let store_b = SessionStore::new(dir.path().join("b"));
        let mut session_b = new_session(&store_b);
        append_text(&store_b, &mut session_b, "beta needle content");

        let mut index = SessionSearchIndex::open(dir.path().join("index")).expect("open");
        index.rebuild(&store_a).expect("rebuild a");
        assert_eq!(index.search("alpha", 10).expect("alpha").len(), 1);

        index.rebuild(&store_b).expect("rebuild b");
        assert!(index.search("alpha", 10).expect("alpha").is_empty());
        assert_eq!(index.search("beta", 10).expect("beta").len(), 1);
    }

    #[test]
    fn search_respects_the_limit_across_sessions() {
        let dir = tempfile::tempdir().expect("tempdir");
        let store = SessionStore::new(dir.path().join("sessions"));
        for text in ["shared needle one", "shared needle two"] {
            let mut session = new_session(&store);
            append_text(&store, &mut session, text);
        }

        let mut index = SessionSearchIndex::open(dir.path().join("index")).expect("open");
        index.rebuild(&store).expect("rebuild");
        assert_eq!(index.search("shared needle", 10).expect("all").len(), 2);
        assert_eq!(index.search("shared needle", 1).expect("limited").len(), 1);
    }

    #[test]
    fn snippets_flatten_newlines() {
        let dir = tempfile::tempdir().expect("tempdir");
        let store = SessionStore::new(dir.path().join("sessions"));
        let mut session = new_session(&store);
        append_text(
            &store,
            &mut session,
            "first line needle target\nsecond line target context",
        );

        let mut index = SessionSearchIndex::open(dir.path().join("index")).expect("open");
        index.rebuild(&store).expect("rebuild");
        let hits = index.search("needle", 10).expect("search");
        assert_eq!(hits.len(), 1);
        assert!(!hits[0].snippet.contains('\n'), "{}", hits[0].snippet);
        assert!(hits[0].snippet.contains("needle"), "{}", hits[0].snippet);
    }

    #[test]
    fn fts_operators_and_quotes_are_treated_literally() {
        let dir = tempfile::tempdir().expect("tempdir");
        let store = SessionStore::new(dir.path().join("sessions"));
        let mut session = new_session(&store);
        append_text(&store, &mut session, "needle target content");

        let mut index = SessionSearchIndex::open(dir.path().join("index")).expect("open");
        index.rebuild(&store).expect("rebuild");
        for query in [
            "needle AND target",
            "needle OR missing",
            "needle*",
            "needle-target",
            "\"needle\"",
            "needle\"target",
        ] {
            let hits = index.search(query, 10).expect(query);
            assert!(
                hits.is_empty(),
                "operator query {query:?} matched {} hits",
                hits.len()
            );
        }
    }

    #[test]
    fn rebuild_skips_blank_event_text() {
        let dir = tempfile::tempdir().expect("tempdir");
        let store = SessionStore::new(dir.path().join("sessions"));
        let mut session = new_session(&store);
        append_text(&store, &mut session, "   ");
        let seq = session.next_seq();
        store
            .append(
                &mut session,
                SessionEvent::ToolResult {
                    seq,
                    at: "2026-01-01T00:00:00Z".into(),
                    turn: TurnId::new(),
                    tool_call_id: "call".into(),
                    name: "bash".into(),
                    content: "  \n ".into(),
                    is_error: false,
                },
            )
            .expect("append empty tool result");
        append_text(&store, &mut session, "real needle text");

        let mut index = SessionSearchIndex::open(dir.path().join("index")).expect("open");
        assert_eq!(index.rebuild(&store).expect("rebuild"), 1);
        assert_eq!(index.search("real needle", 10).expect("search").len(), 1);
    }

    #[test]
    fn open_maps_filesystem_and_sqlite_failures() {
        let dir = tempfile::tempdir().expect("tempdir");

        let blocked = dir.path().join("blocked");
        std::fs::write(&blocked, b"x").expect("write");
        let error = match SessionSearchIndex::open(&blocked) {
            Ok(_) => panic!("file path must not open"),
            Err(error) => error,
        };
        assert!(
            matches!(error, SearchError::Io(ref message) if !message.is_empty()),
            "{error}"
        );

        let root = dir.path().join("index");
        std::fs::create_dir_all(root.join("search.sqlite")).expect("create dir");
        let error = match SessionSearchIndex::open(&root) {
            Ok(_) => panic!("directory path must not open"),
            Err(error) => error,
        };
        assert!(
            matches!(error, SearchError::Sqlite(ref message) if !message.is_empty()),
            "{error}"
        );
    }

    #[test]
    fn error_conversions_and_display_keep_context() {
        let error = SearchError::from(DshrError::config("bad config"));
        assert!(
            matches!(error, SearchError::Io(ref message) if message == "bad config"),
            "{error}"
        );
        assert_eq!(error.to_string(), "search index I/O: bad config");

        let error = SearchError::from(rusqlite::Error::QueryReturnedNoRows);
        assert!(matches!(error, SearchError::Sqlite(_)), "{error}");
        assert!(error.to_string().starts_with("search index: "), "{error}");
    }
}

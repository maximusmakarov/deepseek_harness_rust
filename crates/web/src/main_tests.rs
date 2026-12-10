// unwrap-audit: test-file
//! Tests for the web shell root (`main.rs`).

use super::*;

#[cfg(test)]
mod session_feed_tests {
    use super::*;

    fn summary(id: &str, created_at: &str, turns: usize) -> SessionSummary {
        SessionSummary {
            id: id.to_owned(),
            title: None,
            created_at: created_at.to_owned(),
            model: "test-model".to_owned(),
            cwd: String::new(),
            turns,
        }
    }

    #[test]
    fn a_new_session_is_inserted_newest_first() {
        let mut sessions = vec![summary("ses_a", "2026-11-16T10:00:00Z", 1)];
        merge_session_summary(&mut sessions, summary("ses_b", "2026-11-16T11:00:00Z", 0));
        assert_eq!(
            sessions.iter().map(|s| s.id.as_str()).collect::<Vec<_>>(),
            vec!["ses_b", "ses_a"]
        );
        merge_session_summary(&mut sessions, summary("ses_c", "2026-11-16T09:00:00Z", 0));
        assert_eq!(
            sessions.iter().map(|s| s.id.as_str()).collect::<Vec<_>>(),
            vec!["ses_b", "ses_a", "ses_c"]
        );
    }

    #[test]
    fn a_known_session_is_replaced_in_place() {
        let mut sessions = vec![
            summary("ses_b", "2026-11-16T11:00:00Z", 0),
            summary("ses_a", "2026-11-16T10:00:00Z", 1),
        ];
        merge_session_summary(&mut sessions, summary("ses_a", "2026-11-16T10:00:00Z", 3));
        assert_eq!(sessions.len(), 2);
        assert_eq!(sessions[1].id, "ses_a");
        assert_eq!(sessions[1].turns, 3);
    }

    #[test]
    fn feed_frames_parse_and_other_types_are_ignored() {
        let frame = r#"{"type":"session","session":{"id":"ses_1","created_at":"2026-11-16T10:00:00Z","model":"m","turns":2}}"#;
        let parsed = parse_session_feed(frame).expect("summary");
        assert_eq!(parsed.id, "ses_1");
        assert_eq!(parsed.turns, 2);
        assert!(parse_session_feed(r#"{"type":"resync"}"#).is_none());
        assert!(parse_session_feed("not json").is_none());
    }
}

#[cfg(test)]
mod dock_tests {
    use super::*;
    use crate::ui::chat::ToolCallView;

    fn todo_call(items: Value) -> ToolCallView {
        ToolCallView {
            id: "call-1".to_owned(),
            name: "todo".to_owned(),
            input: serde_json::json!({ "items": items }),
            summary: String::new(),
            ok: Some(true),
            result: String::new(),
        }
    }

    fn node_with(calls: Vec<ToolCallView>) -> ChatNode {
        ChatNode {
            calls,
            ..ChatNode::placeholder(0)
        }
    }

    #[test]
    fn the_last_todo_call_wins() {
        let first = node_with(vec![todo_call(serde_json::json!([
            {"content": "old", "status": "pending"}
        ]))]);
        let second = node_with(vec![todo_call(serde_json::json!([
            {"content": "read", "status": "completed"},
            {"content": "write", "status": "in_progress"},
            {"content": "verify", "status": "pending"}
        ]))]);
        let todos = current_todos(&[first, second]);
        assert_eq!(todos.len(), 3);
        assert_eq!(todos[0].content, "read");
        assert_eq!(todos[1].status, "in_progress");
    }

    #[test]
    fn a_malformed_or_missing_todo_input_keeps_the_previous_plan() {
        let call = ToolCallView {
            name: "todo".to_owned(),
            input: Value::Null,
            ..todo_call(serde_json::json!([]))
        };
        let todos = current_todos(&[node_with(vec![call])]);
        assert!(todos.is_empty());

        let other = ChatNode {
            calls: vec![ToolCallView {
                name: "bash".to_owned(),
                ..todo_call(serde_json::json!([]))
            }],
            ..ChatNode::placeholder(1)
        };
        assert!(current_todos(&[other]).is_empty());
    }
}

#[cfg(test)]
mod account_tests {
    use super::*;

    #[test]
    fn an_older_health_reply_still_projects_the_account_fields() {
        let health: HealthResponse = serde_json::from_value(serde_json::json!({
            "version": "0.1.0",
            "permission_mode": "workspace_write"
        }))
        .expect("health");
        assert_eq!(health.version, "0.1.0");
        assert!(health.home.is_empty());
        // Servers that predate the identity handshake keep onboarding on.
        assert!(health.credential_onboarding);
        assert!(!health.desktop);
    }

    #[test]
    fn empty_account_cells_read_as_a_dash() {
        assert_eq!(or_dash(""), "—");
        assert_eq!(or_dash("   "), "—");
        assert_eq!(or_dash("/Users/me/.dshr"), "/Users/me/.dshr");
    }
}

#[cfg(test)]
mod plugin_update_tests {
    use super::*;

    fn update(latest: &str) -> PluginUpdate {
        PluginUpdate {
            latest: latest.to_owned(),
            error: String::new(),
        }
    }

    #[test]
    fn an_unchecked_plugin_stays_quiet() {
        assert_eq!(update_state("1.4.2", None), UpdateState::Unknown);
    }

    #[test]
    fn a_matching_or_older_registry_version_is_current() {
        assert_eq!(
            update_state("1.4.2", Some(&update("1.4.2"))),
            UpdateState::Current
        );
    }

    #[test]
    fn a_newer_registry_version_offers_the_update() {
        assert_eq!(
            update_state("1.4.2", Some(&update("1.5.0"))),
            UpdateState::Available("1.5.0".to_owned())
        );
    }

    #[test]
    fn a_failed_check_is_reported_and_never_offers_an_update() {
        let failed = PluginUpdate {
            latest: String::new(),
            error: "network".to_owned(),
        };
        assert_eq!(update_state("1.4.2", Some(&failed)), UpdateState::Failed);
    }
}

#[cfg(test)]
mod access_tests {
    use super::*;

    #[test]
    fn auto_review_needs_a_workspace_server() {
        assert!(access_available("workspace_write", "auto_review"));
        assert!(access_available("danger_full", "auto_review"));
        assert!(!access_available("read_only", "auto_review"));
        assert!(
            ACCESS_OPTIONS
                .iter()
                .find(|option| option.key == "auto_review")
                .is_some_and(|option| option.experimental)
        );
    }

    #[test]
    fn wide_tracks_the_sidebar_geometry() {
        assert!(host_wide(false, 280));
        assert!(!host_wide(true, 280));
        assert!(!host_wide(false, 150));
        assert!(host_wide(false, 200));
    }

    #[test]
    fn enter_submits_only_when_allowed() {
        // Default: plain Enter sends, Shift+Enter is a newline.
        assert!(sends_on_enter(true, false, false, false, false));
        assert!(!sends_on_enter(true, true, false, false, false));
        // Toggle off: plain Enter is a newline, Ctrl/Cmd+Enter still sends.
        assert!(!sends_on_enter(false, false, false, false, false));
        assert!(sends_on_enter(false, false, true, false, false));
        assert!(sends_on_enter(false, false, false, true, false));
        // IME composition and Shift never submit.
        assert!(!sends_on_enter(true, false, false, false, true));
        assert!(!sends_on_enter(false, true, true, true, false));
    }
}

#[cfg(test)]
mod attachment_tests {
    use super::*;

    #[test]
    fn only_images_contribute_previews() {
        let image = UiAttachment {
            id: 1,
            name: "pixel.png".to_owned(),
            media_type: "image/png".to_owned(),
            data: String::new(),
            preview: "data:image/png;base64,AAAA".to_owned(),
        };
        let text = UiAttachment {
            id: 2,
            name: "notes.txt".to_owned(),
            media_type: "text/plain".to_owned(),
            data: String::new(),
            preview: String::new(),
        };
        assert_eq!(
            attachment_previews(&[image, text]),
            vec!["data:image/png;base64,AAAA".to_owned()]
        );
    }

    #[test]
    fn chips_label_the_file_kind() {
        assert_eq!(
            dshr_attachment::kind_label("application/pdf", "a.pdf"),
            "PDF"
        );
        assert_eq!(dshr_attachment::kind_label("text/plain", "a.txt"), "TXT");
        assert_eq!(dshr_attachment::kind_label("image/jpeg", "a.jpg"), "IMG");
    }
}

#[cfg(test)]
mod session_search_tests {
    use super::*;

    #[test]
    fn search_matches_title_id_and_model() {
        let session = SessionSummary {
            id: "ses_01a2".to_owned(),
            title: Some("Release notes".to_owned()),
            created_at: "2026-12-08T10:00:00Z".to_owned(),
            model: "deepseek-flash".to_owned(),
            cwd: String::new(),
            turns: 2,
        };
        assert!(session_matches(&session, "release"));
        assert!(session_matches(&session, "ses_01"));
        assert!(session_matches(&session, "flash"));
        assert!(!session_matches(&session, "zzz"));
    }
}

#[cfg(test)]
mod queue_persist_tests {
    use super::*;

    #[test]
    fn a_queued_turn_round_trips_through_the_persisted_shape() {
        let turn = QueuedTurn {
            id: 1,
            text: "follow-up".to_owned(),
            preset: "plan".to_owned(),
            access: "auto_review".to_owned(),
            attachments: vec![
                UiAttachment {
                    id: 1,
                    name: "pixel.png".to_owned(),
                    media_type: "image/png".to_owned(),
                    data: "AAAA".to_owned(),
                    preview: "data:image/png;base64,AAAA".to_owned(),
                },
                UiAttachment {
                    id: 2,
                    name: "notes.txt".to_owned(),
                    media_type: "text/plain".to_owned(),
                    data: "aGk=".to_owned(),
                    preview: String::new(),
                },
            ],
        };
        let value = queued_turn_value(&turn);
        let back = queued_turn_from_value(&value, 7).expect("turn");
        assert_eq!(back.id, 7);
        assert_eq!(back.text, "follow-up");
        assert_eq!(back.preset, "plan");
        assert_eq!(back.access, "auto_review");
        assert_eq!(back.attachments.len(), 2);
        assert_eq!(back.attachments[0].preview, "data:image/png;base64,AAAA");
        assert!(back.attachments[1].preview.is_empty());
    }

    #[test]
    fn empty_and_unknown_fields_fall_back_to_defaults() {
        assert!(queued_turn_from_value(&serde_json::json!({"prompt": "  "}), 1).is_none());
        let back = queued_turn_from_value(
            &serde_json::json!({"prompt": "x", "preset": "nope", "access": "nope"}),
            1,
        )
        .expect("turn");
        assert_eq!(back.preset, "coding");
        assert_eq!(back.access, "workspace_write");
    }
}

#[cfg(test)]
mod store_tests {
    use super::*;

    #[test]
    fn store_keys_are_namespaced_by_plugin() {
        assert_eq!(
            store_storage_key("ui-kit", "panel").as_deref(),
            Some("dshr.store.ui-kit.panel")
        );
        // A scope suffix is part of the runtime's key, not of the namespace.
        assert_eq!(
            store_storage_key("ui-kit", "panel:session-1").as_deref(),
            Some("dshr.store.ui-kit.panel:session-1")
        );
    }

    #[test]
    fn empty_or_oversized_store_names_are_refused() {
        assert!(store_storage_key("", "panel").is_none());
        assert!(store_storage_key("ui-kit", "").is_none());
        let long_key = "k".repeat(STORE_KEY_LIMIT + 1);
        assert!(store_storage_key("ui-kit", &long_key).is_none());
        let long_plugin = "p".repeat(STORE_PLUGIN_LIMIT + 1);
        assert!(store_storage_key(&long_plugin, "panel").is_none());
        // Control characters would let a key forge another line/document.
        assert!(store_storage_key("ui-kit", "pan\nel").is_none());
    }

    #[test]
    fn store_values_above_the_cap_are_refused() {
        let oversized = "x".repeat(STORE_VALUE_LIMIT + 1);
        assert_eq!(
            store_write("ui-kit", "panel", &oversized),
            Err("store value is too large")
        );
    }
}

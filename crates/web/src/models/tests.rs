// unwrap-audit: test-file
//! Tests for the Models section model layer (moved out of `mod.rs`).

use super::*;

fn draft() -> ProviderDraft {
    ProviderDraft {
        id: "deepseek-official".into(),
        display_name: "DeepSeek API".into(),
        protocol: "anthropic-messages".into(),
        base_url: String::new(),
        api_key_env: "DEEPSEEK_API_KEY".into(),
        key_reference_source: "catalog".into(),
        models: vec![ModelDraft {
            key: next_model_key(),
            id: "deepseek-flash".into(),
            name: "Flash".into(),
            context_window: "1000000".into(),
            max_tokens: String::new(),
            input: Some(InputTypes {
                text: true,
                image: true,
            }),
            input_default: Vec::new(),
            reasoning_efforts: Some(json!({"high": "high"})),
        }],
        retry: None,
        api_key: String::new(),
        api_key_saved: false,
        api_key_removal: false,
        api_key_mask: None,
        api_key_source: None,
        missing_variable: None,
        configured: false,
        custom: false,
        declared: false,
        account: false,
        default_base_url: Some("https://api.deepseek.com/anthropic".into()),
        default_api_key_env: Some("DEEPSEEK_API_KEY".into()),
    }
}

#[test]
fn draft_body_rejects_bad_endpoints_keys_and_models() {
    let mut value = draft();
    value.base_url = "ftp://example".into();
    assert!(draft_body(&value, Lang::En).is_err());

    let mut value = draft();
    value.api_key_env = "lower-case".into();
    assert!(draft_body(&value, Lang::En).is_err());

    let mut value = draft();
    value.models[0].context_window = "1.5".into();
    assert!(draft_body(&value, Lang::En).is_err());

    let mut value = draft();
    value.models.push(value.models[0].clone());
    assert!(draft_body(&value, Lang::En).is_err());
}

#[test]
fn draft_body_preserves_reasoning_levels_and_input_types() {
    let body = draft_body(&draft(), Lang::En).expect("valid draft");
    assert_eq!(body["protocol"], "anthropic-messages");
    assert_eq!(body["api_key_env"], "DEEPSEEK_API_KEY");
    assert!(body["base_url"].is_null());
    assert_eq!(body["models"][0]["context_window"], 1_000_000);
    assert_eq!(body["models"][0]["input"], json!(["text", "image"]));
    assert_eq!(body["models"][0]["reasoning_efforts"]["high"], "high");
}

#[test]
fn a_catalog_draft_starts_from_its_default_models() {
    let entry = CatalogEntry {
        id: "openai".into(),
        display_name: "OpenAI".into(),
        protocol: "openai-chat".into(),
        default_base_url: Some("https://api.openai.com/v1".into()),
        api_key_env: Some("OPENAI_API_KEY".into()),
        models: vec![
            CatalogModel {
                id: "gpt-4o-mini".into(),
                name: "GPT-4o mini".into(),
                ..CatalogModel::default()
            },
            CatalogModel {
                id: "gpt-4o".into(),
                name: "GPT-4o".into(),
                ..CatalogModel::default()
            },
        ],
        ..CatalogEntry::default()
    };
    let draft = ProviderDraft::from_catalog(&entry);
    assert_eq!(draft.models.len(), 2);
    assert_eq!(draft.models[1].id, "gpt-4o");
    assert_eq!(draft.api_key_env, "OPENAI_API_KEY");
    assert!(
        draft
            .models
            .iter()
            .all(|model| model.input.is_none() && display_input(model).text)
    );
    // The OpenAI routes declare no levels, so the draft keeps the field
    // absent rather than inventing a declaration.
    assert!(
        draft
            .models
            .iter()
            .all(|model| model.reasoning_efforts.is_none())
    );
}

#[test]
fn a_catalog_draft_carries_the_levels_the_catalog_declares() {
    let levels = ["off", "low", "high", "max"];
    let entry = CatalogEntry {
        id: "deepseek-official".into(),
        display_name: "DeepSeek API".into(),
        protocol: "anthropic-messages".into(),
        models: vec![CatalogModel {
            id: "deepseek-flash".into(),
            name: "DeepSeek Flash".into(),
            input: vec!["text".into()],
            reasoning_levels: levels.iter().map(|level| (*level).to_owned()).collect(),
        }],
        ..CatalogEntry::default()
    };
    let draft = ProviderDraft::from_catalog(&entry);
    let efforts = draft.models[0]
        .reasoning_efforts
        .clone()
        .expect("a declaration");
    assert!(reasoning_enabled(&Some(efforts.clone())));
    let entries = reasoning_entries(&Some(efforts));
    // The map itself does not carry an order; the control reimposes the
    // escalation order the catalog declared.
    let declared: Vec<String> = entries.iter().map(|(level, _)| level.clone()).collect();
    assert_eq!(offered_levels(&declared), levels);
    assert!(entries.iter().all(|(level, value)| level == value));
    // The levels the catalog leaves out are declared unsupported, so the
    // config layer's defaults cannot offer them.
    let full = draft.models[0]
        .reasoning_efforts
        .clone()
        .expect("a declaration");
    for level in REASONING_LEVELS {
        if levels.contains(&level) {
            assert_eq!(full[level], Value::String(level.to_owned()), "{level}");
        } else {
            assert!(full[level].is_null(), "{level} must be declared null");
        }
    }
}

fn levels_of(value: &Value) -> Vec<String> {
    let declared: Vec<String> = reasoning_entries(&Some(value.clone()))
        .into_iter()
        .map(|(level, _)| level)
        .collect();
    offered_levels(&declared)
}

#[test]
fn turning_reasoning_on_follows_the_catalog() {
    let snapshot: ModelsSnapshot = serde_json::from_value(json!({
        "catalog": [{
            "id": "deepseek-account",
            "models": [{
                "id": "deepseek-flash",
                "reasoning_levels": ["off", "low", "high", "max"]
            }]
        }]
    }))
    .expect("a catalog snapshot");

    // The catalog's list wins: `medium` would be rejected by the endpoint
    // and `max` would otherwise be dropped.
    let seeded = reasoning_seed(Some(&snapshot), "deepseek-account", "deepseek-flash");
    assert_eq!(levels_of(&seeded), ["off", "low", "high", "max"]);
    assert!(seeded["medium"].is_null());
    assert!(seeded["minimal"].is_null());

    // A model the catalog does not describe keeps the generic default, as
    // does a snapshot that has not arrived yet.
    assert_eq!(
        levels_of(&reasoning_seed(
            Some(&snapshot),
            "deepseek-account",
            "custom-model"
        )),
        ["off", "low", "medium", "high"]
    );
    assert_eq!(
        levels_of(&reasoning_seed(None, "deepseek-account", "deepseek-flash")),
        ["off", "low", "medium", "high"]
    );
}

#[test]
fn reasoning_rows_round_trip_and_refuse_bad_declarations() {
    let entries = vec![
        ("off".to_owned(), "off".to_owned()),
        ("high".to_owned(), "high".to_owned()),
    ];
    let value = reasoning_object(&entries);
    assert!(reasoning_enabled(&Some(value.clone())));
    let round = reasoning_entries(&Some(value));
    assert_eq!(round.len(), 2);
    assert!(round.contains(&("off".to_owned(), "off".to_owned())));
    assert!(round.contains(&("high".to_owned(), "high".to_owned())));

    let mut value = draft();
    value.models[0].reasoning_efforts = Some(json!({}));
    assert!(draft_body(&value, Lang::En).is_err());

    let mut value = draft();
    value.models[0].reasoning_efforts = Some(json!({"banana": "high"}));
    assert!(draft_body(&value, Lang::En).is_err());

    let mut value = draft();
    value.models[0].reasoning_efforts = Some(json!({"high": "  "}));
    assert!(draft_body(&value, Lang::En).is_err());

    let mut value = draft();
    value.models[0].reasoning_efforts = Some(json!(true));
    assert!(draft_body(&value, Lang::En).is_err());

    let mut value = draft();
    value.models[0].reasoning_efforts = Some(json!(false));
    assert!(draft_body(&value, Lang::En).is_ok());
}

#[test]
fn an_unsupported_level_survives_an_edit_and_still_saves() {
    let original = Some(json!({"off": "off", "medium": null, "high": "high"}));
    // The editor only renders the levels that carry a value.
    let mut rows = reasoning_entries(&original);
    assert_eq!(rows.len(), 2);
    let high = rows
        .iter()
        .position(|(level, _)| level == "high")
        .expect("the supported high level renders");
    rows[high].1 = "gpt-high".to_owned();
    let saved = reasoning_object_with(&rows, &original);
    assert_eq!(saved["medium"], Value::Null);
    assert_eq!(saved["high"], "gpt-high");
    assert_eq!(saved["off"], "off");

    // The server accepts the post: `null` is a declaration, not an error.
    let mut value = draft();
    value.models[0].reasoning_efforts = Some(saved);
    assert!(draft_body(&value, Lang::En).is_ok());
}

#[test]
fn offered_levels_follow_the_declaration_and_the_escalation_order() {
    // Declared order in the map is not the order the control shows.
    let declared = vec!["high".to_owned(), "off".to_owned(), "low".to_owned()];
    assert_eq!(offered_levels(&declared), ["off", "low", "high"]);

    // A model that declares nothing gets no control at all.
    assert!(offered_levels(&[]).is_empty());
    // One level is not a choice.
    assert_eq!(offered_levels(&["off".to_owned()]), ["off"]);
    // Unknown declarations are dropped rather than shown and rejected later.
    assert_eq!(
        offered_levels(&["banana".to_owned(), "max".to_owned()]),
        ["max"]
    );
}

#[test]
fn an_active_request_only_sends_a_selected_level() {
    let default = serde_json::to_value(ActiveRequest {
        provider: "deepseek".into(),
        model: "deepseek-flash".into(),
        reasoning_effort: None,
    })
    .expect("body");
    assert_eq!(
        default,
        json!({"provider": "deepseek", "model": "deepseek-flash"})
    );

    let selected = serde_json::to_value(ActiveRequest {
        provider: "deepseek".into(),
        model: "deepseek-flash".into(),
        reasoning_effort: Some("high".into()),
    })
    .expect("body");
    assert_eq!(
        selected,
        json!({"provider": "deepseek", "model": "deepseek-flash", "reasoning_effort": "high"})
    );
}

#[test]
fn the_active_selection_reads_the_stored_level() {
    let selection: ActiveSelection = serde_json::from_value(json!({
        "provider": "deepseek",
        "model": "deepseek-flash",
        "reasoning_effort": "max"
    }))
    .expect("selection");
    assert_eq!(selection.reasoning_effort.as_deref(), Some("max"));

    // Older servers omit the field; that is the provider default.
    let selection: ActiveSelection =
        serde_json::from_value(json!({"provider": "deepseek", "model": "flash"}))
            .expect("selection");
    assert_eq!(selection.reasoning_effort, None);
}

fn candidate(id: &str) -> DiscoveredModel {
    DiscoveredModel {
        id: id.to_owned(),
        name: id.to_owned(),
        ..DiscoveredModel::default()
    }
}

fn model_row(id: &str) -> ModelDraft {
    ModelDraft {
        key: next_model_key(),
        id: id.to_owned(),
        name: String::new(),
        context_window: String::new(),
        max_tokens: String::new(),
        input: None,
        input_default: Vec::new(),
        reasoning_efforts: None,
    }
}

#[test]
fn discovery_merges_checked_candidates_and_keeps_unlisted_rows() {
    let selected = std::collections::BTreeSet::from(["new".to_owned()]);
    let merged = merge_discovered(
        &[model_row("kept"), model_row("listed")],
        &[candidate("listed"), candidate("new")],
        &selected,
        Lang::En,
    )
    .expect("merge");
    let ids: Vec<&str> = merged.iter().map(|model| model.id.as_str()).collect();
    assert_eq!(ids, vec!["kept", "new"]);

    let empty = merge_discovered(&[], &[candidate("new")], &selected, Lang::En).expect("first add");
    assert_eq!(empty[0].id, "new");

    let refused = merge_discovered(
        &[model_row("listed")],
        &[candidate("listed")],
        &std::collections::BTreeSet::new(),
        Lang::En,
    );
    assert!(refused.is_err());
}

#[test]
fn derives_conventional_key_references() {
    assert_eq!(
        derive_key_ref("deepseek-official"),
        "DEEPSEEK_OFFICIAL_API_KEY"
    );
    assert_eq!(derive_key_ref("my_gateway"), "MY_GATEWAY_API_KEY");
    assert_eq!(derive_key_ref("a.b c"), "A_B_C_API_KEY");
}

#[test]
fn provider_card_owner_addresses_the_route_as_the_settings_namespace() {
    let row = ProviderRow {
        id: "zeta-gateway".into(),
        display_name: "Zeta Gateway".into(),
        protocol: "openai-chat".into(),
        configured: true,
        active: true,
        declared: true,
        effective_base_url: Some("https://zeta.example/v1".into()),
        base_url_env: vec!["ZETA_BASE_URL".into()],
        credential_configured: Some(true),
        ..ProviderRow::default()
    };
    let owner = provider_card_owner(&row);
    assert_eq!(owner["provider"]["settingsNs"], "zeta-gateway");
    assert_eq!(owner["provider"]["settingsPath"], json!([]));
    assert_eq!(owner["provider"]["baseURLEnv"], json!(["ZETA_BASE_URL"]));
    assert_eq!(owner["configured"], true);
    assert_eq!(owner["keyConfigured"], true);
}

#[test]
fn fallback_hints_name_only_variables_the_adapter_reads() {
    assert_eq!(
        fallback_env("anthropic-messages", "DSH_DEEPSEEK_TOKEN"),
        vec!["DEEPSEEK_API_KEY"]
    );
    assert_eq!(
        fallback_env("openai-chat", "ROUTERAI_API_KEY"),
        vec!["OPENAI_API_KEY"]
    );
    assert!(fallback_env("unknown-protocol", "X_API_KEY").is_empty());
}

#[test]
fn live_snapshots_never_move_the_revision_backwards() {
    let current = ModelsSnapshot {
        revision: 3,
        credentials_revision: 2,
        ..ModelsSnapshot::default()
    };
    let older = ModelsSnapshot {
        revision: 2,
        credentials_revision: 2,
        ..ModelsSnapshot::default()
    };
    assert_eq!(
        merge_snapshot(Some(current.clone()), older.clone())
            .expect("snapshot")
            .revision,
        3
    );
    // The credentials document has its own revision: a key write must not
    // be dropped just because no profile changed.
    let newer_credentials = ModelsSnapshot {
        revision: 3,
        credentials_revision: 3,
        ..ModelsSnapshot::default()
    };
    assert_eq!(
        merge_snapshot(Some(current), newer_credentials)
            .expect("snapshot")
            .credentials_revision,
        3
    );
    assert_eq!(merge_snapshot(None, older).expect("snapshot").revision, 2);
}

#[test]
fn provider_feed_frames_parse_only_the_snapshot_shape() {
    let data = r#"{"type":"providers","snapshot":{"revision":4,"credentials_revision":1,"active":{"provider":"openai","model":"m"},"providers":[{"id":"openai","key_env_fallbacks":["OPENAI_API_KEY"]}]}}"#;
    let parsed = parse_provider_snapshot(data).expect("snapshot");
    assert_eq!(parsed.revision, 4);
    assert_eq!(parsed.active.model, "m");
    assert_eq!(
        parsed.providers[0].key_env_fallbacks,
        vec!["OPENAI_API_KEY".to_owned()]
    );
    assert!(parse_provider_snapshot(r#"{"type":"apply_error","error":"x"}"#).is_none());
    assert!(parse_provider_snapshot("not json").is_none());
}

#[test]
fn typed_keys_refuse_environment_lines_and_quotes() {
    assert!(valid_api_key("sk-1234567890"));
    assert!(valid_api_key("  sk-1234567890  "));
    assert!(!valid_api_key(""));
    assert!(!valid_api_key("has space"));
    assert!(!valid_api_key("DEEPSEEK_API_KEY=sk-123"));
    assert!(!valid_api_key("\"sk-123\""));
    assert!(!valid_api_key("'sk-123'"));
    assert!(valid_api_key("sk-abc=def"));
}

#[test]
fn a_declared_draft_sends_its_display_name_but_a_catalog_draft_does_not() {
    let mut custom = draft();
    custom.custom = true;
    custom.declared = true;
    custom.api_key_env = String::new();
    custom.display_name = "Acme Gateway".into();
    let body = draft_body(&custom, Lang::En).expect("body");
    assert_eq!(body["display_name"], "Acme Gateway");
    assert_eq!(body["protocol"], "anthropic-messages");

    custom.custom = false;
    custom.declared = false;
    let body = draft_body(&custom, Lang::En).expect("body");
    assert!(body["display_name"].is_null());

    custom.custom = true;
    custom.declared = true;
    custom.display_name = "  ".into();
    let body = draft_body(&custom, Lang::En).expect("body");
    assert!(body["display_name"].is_null());
}

#[test]
fn retry_drafts_round_trip_and_keep_inherited_fields_absent() {
    let stored = json!({
        "mode": "normal",
        "max_retries": 3,
        "retryable_codes": ["RATE_LIMIT", "SERVER"],
        "backoff": {"initial_delay_ms": 250, "max_delay_ms": 2500, "jitter_ratio": 0.2}
    });
    let draft = RetryDraft::from_value(&stored).expect("retry draft");
    assert_eq!(draft.mode, "normal");
    assert_eq!(draft.max_retries.as_deref(), Some("3"));
    assert_eq!(
        draft.codes,
        Some(vec!["RATE_LIMIT".to_owned(), "SERVER".to_owned()])
    );
    assert_eq!(draft.initial_delay.as_deref(), Some("250"));
    assert_eq!(draft.max_delay.as_deref(), Some("2500"));
    assert_eq!(draft.jitter.as_deref(), Some("0.2"));
    let body = retry_body(&draft, Lang::En).expect("valid retry");
    assert_eq!(body["mode"], "normal");
    assert_eq!(body["max_retries"], 3);
    assert_eq!(body["backoff"]["initial_delay_ms"], 250);

    // A draft with no stored fields writes the inherited policy back as
    // `null`, so the adapter defaults keep applying.
    let inherited = RetryDraft::new("normal");
    assert!(inherited.is_inherited());
    assert!(
        retry_body(&inherited, Lang::En)
            .expect("inherited")
            .is_null()
    );

    // A single changed field stays explicit; the rest remains inherited.
    let mut partial = RetryDraft::new("normal");
    partial.max_retries = Some("7".into());
    let body = retry_body(&partial, Lang::En).expect("partial");
    assert_eq!(body["max_retries"], 7);
    assert!(body.get("retryable_codes").is_none());
    assert!(body["backoff"].is_null());

    let mut invalid = draft.clone();
    invalid.codes = Some(Vec::new());
    assert!(matches!(
        retry_body(&invalid, Lang::En),
        Err(message) if message.contains("at least one")
    ));
    let mut invalid = draft.clone();
    invalid.initial_delay = Some("5000".into());
    invalid.max_delay = Some("1000".into());
    assert!(matches!(
        retry_body(&invalid, Lang::En),
        Err(message) if message.contains("exceed")
    ));
    let mut invalid = draft.clone();
    invalid.jitter = Some("2".into());
    assert!(retry_body(&invalid, Lang::En).is_err());

    let always = RetryDraft {
        mode: "always".into(),
        ..draft
    };
    let body = retry_body(&always, Lang::En).expect("always policy");
    assert_eq!(body["mode"], "always");
    assert!(body["retryable_codes"].is_null());
}

#[test]
fn model_rows_default_to_text_and_keep_reasoning() {
    let model = ModelInfo {
        id: "custom".into(),
        reasoning_efforts: Some(json!({"low": "low"})),
        ..ModelInfo::default()
    };
    let draft = model_draft(&model);
    // An empty profile field inherits; the editor falls back to text.
    assert!(draft.input.is_none());
    let shown = display_input(&draft);
    assert!(shown.text);
    assert!(!shown.image);
    assert_eq!(draft.reasoning_efforts, Some(json!({"low": "low"})));
}

#[test]
fn input_inheritance_is_preserved_until_the_checkboxes_are_used() {
    let mut provider = draft();
    provider.models[0].input = None;
    let body = draft_body(&provider, Lang::En).expect("body");
    assert_eq!(body["models"][0]["input"], json!([]));

    provider.models[0].input = Some(InputTypes {
        text: false,
        image: true,
    });
    let body = draft_body(&provider, Lang::En).expect("body");
    assert_eq!(body["models"][0]["input"], json!(["image"]));

    provider.models[0].input = Some(InputTypes {
        text: false,
        image: false,
    });
    assert!(draft_body(&provider, Lang::En).is_err());
}

#[test]
fn discovery_keeps_capacities_and_input_types_of_new_rows() {
    let candidate = DiscoveredModel {
        id: "new".into(),
        name: "New".into(),
        context_window: Some(128_000),
        max_tokens: Some(8_192),
        input: vec!["image".into()],
    };
    let existing = model_row("kept");
    let merged = merge_discovered(
        &[existing],
        &[candidate],
        &std::collections::BTreeSet::from(["new".to_owned()]),
        Lang::En,
    )
    .expect("merge");
    let added = merged
        .iter()
        .find(|model| model.id == "new")
        .expect("new row");
    assert_eq!(added.context_window, "128000");
    assert_eq!(added.max_tokens, "8192");
    assert_eq!(
        added.input,
        Some(InputTypes {
            text: false,
            image: true
        })
    );
    // Rows the reply does not list keep their fields untouched.
    let kept = merged
        .iter()
        .find(|model| model.id == "kept")
        .expect("kept");
    assert!(kept.input.is_none());
}

#[test]
fn reordering_keeps_every_model_field() {
    let mut models = vec![model_row("a"), model_row("b"), model_row("c")];
    models[0].name = "A".into();
    move_model(&mut models, 0, 2);
    let ids: Vec<&str> = models.iter().map(|model| model.id.as_str()).collect();
    assert_eq!(ids, ["b", "c", "a"]);
    assert_eq!(models[2].name, "A");
    move_model(&mut models, 99, 0);
    assert_eq!(models.len(), 3);
}

#[test]
fn reasoning_rows_follow_escalation_and_reset_values_correctly() {
    let value = Some(json!({
        "max": "max",
        "off": "off",
        "high": "gpt-high",
        "low": "low"
    }));
    let levels: Vec<String> = ordered_reasoning_entries(&value)
        .into_iter()
        .map(|(level, _)| level)
        .collect();
    assert_eq!(levels, ["off", "low", "high", "max"]);
    assert_eq!(
        reasoning_value_after_change("high", "high", "medium"),
        "medium"
    );
    assert_eq!(
        reasoning_value_after_change("high", "gpt-high", "medium"),
        "gpt-high"
    );
    assert_eq!(
        reasoning_value_after_change("high", "custom", "medium"),
        "custom"
    );
    assert_eq!(
        reasoning_value_after_change("medium", "custom", "off"),
        "off"
    );
    assert_eq!(reasoning_value_after_change("off", "off", "low"), "low");
}

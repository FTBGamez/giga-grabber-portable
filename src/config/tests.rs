use super::{Config, DownloadsLayout, GraphPlacement, GraphStyle, GraphWindow};

#[test]
fn display_preferences_default_to_visible() {
    let config = Config::default();

    assert_eq!(config.layout, DownloadsLayout::default());
    assert!(config.layout.show_progress_bars);
    assert!(config.layout.show_download_sizes);
    assert!(config.layout.show_error_log);
    assert!(!config.layout.graphs.enabled);
}

#[test]
fn legacy_config_missing_display_preferences_defaults_to_visible() {
    let mut legacy_config = serde_json::to_value(Config::default()).unwrap();
    let fields = legacy_config.as_object_mut().unwrap();
    for key in [
        "show_progress_bars",
        "show_download_sizes",
        "show_download_speeds",
        "show_download_controls",
        "show_bulk_controls",
        "show_data_used",
        "show_error_log",
        "compact_downloads",
        "graphs",
    ] {
        assert!(fields.remove(key).is_some(), "{key} is not a top-level key");
    }

    let config: Config = serde_json::from_value(legacy_config).unwrap();

    assert_eq!(config.layout, DownloadsLayout::default());
}

#[test]
fn v1_3_config_with_hidden_sizes_keeps_its_choice_and_gains_new_defaults() {
    // config.json as written by Giga Grabber 1.3.7, before the layout and graph options.
    let config: Config = serde_json::from_str(
        r#"{
            "theme": "Dracula",
            "check_for_updates": false,
            "persist_download_sessions": true,
            "show_progress_bars": true,
            "show_download_sizes": false,
            "max_workers": 4,
            "concurrency_budget": 25,
            "max_retries": 5,
            "timeout": { "secs": 20, "nanos": 0 },
            "max_retry_delay": { "secs": 30, "nanos": 0 },
            "min_retry_delay": { "secs": 10, "nanos": 0 },
            "proxy_mode": "None",
            "proxies": []
        }"#,
    )
    .unwrap();

    assert_eq!(config.theme, "Dracula");
    assert_eq!(config.max_workers, 4);
    assert_eq!(config.download_dir, None);
    assert!(config.resume_after_limit);
    assert!(config.layout.show_progress_bars);
    assert!(!config.layout.show_download_sizes);
    assert!(config.layout.show_download_speeds);
    assert!(config.layout.show_error_log);
    assert!(!config.layout.graphs.enabled);
}

#[test]
fn partial_graph_settings_fill_in_missing_fields() {
    let mut value = serde_json::to_value(Config::default()).unwrap();
    value["graphs"] = serde_json::json!({ "enabled": true, "style": "Bars" });

    let config: Config = serde_json::from_value(value).unwrap();

    assert!(config.layout.graphs.enabled);
    assert_eq!(config.layout.graphs.style, GraphStyle::Bars);
    assert_eq!(config.layout.graphs.window, GraphWindow::OneMinute);
    assert!(config.layout.graphs.show_throughput);
}

#[test]
fn disabled_display_preferences_round_trip() {
    let mut config = Config::default();
    config.layout.show_progress_bars = false;
    config.layout.show_download_sizes = false;
    config.layout.show_error_log = false;
    config.layout.compact_downloads = true;
    config.layout.graphs.enabled = true;
    config.layout.graphs.style = GraphStyle::Line;
    config.layout.graphs.window = GraphWindow::FiveMinutes;
    config.layout.graphs.placement = GraphPlacement::AboveDownloads;
    let expected = config.layout;

    let config: Config = serde_json::from_value(serde_json::to_value(config).unwrap()).unwrap();

    assert_eq!(config.layout, expected);
}

#[test]
fn unknown_graph_style_is_rejected() {
    let mut value = serde_json::to_value(Config::default()).unwrap();
    value["graphs"] = serde_json::json!({ "style": "Pie" });

    assert!(serde_json::from_value::<Config>(value).is_err());
}

#[test]
fn restoring_downloads_is_on_for_new_users_and_unchanged_for_others() {
    let data = tempfile::tempdir().unwrap();
    let launch = tempfile::tempdir().unwrap();

    let (config, _) = Config::new(data.path(), launch.path());
    assert!(config.persist_download_sessions);

    let mut existing = serde_json::to_value(config).unwrap();
    for saved in [Some(false), None] {
        let fields = existing.as_object_mut().unwrap();
        fields.remove("persist_download_sessions");
        if let Some(saved) = saved {
            fields.insert("persist_download_sessions".to_string(), saved.into());
        }
        std::fs::write(data.path().join("config.json"), existing.to_string()).unwrap();
        let (config, _) = Config::new(data.path(), launch.path());
        assert!(!config.persist_download_sessions);
    }
}

#[test]
fn portable_config_and_downloads_survive_moving_the_launch_folder() {
    let parent = tempfile::tempdir().unwrap();
    let original = parent.path().join("portable old");
    let moved = parent.path().join("portable new");
    std::fs::create_dir(&original).unwrap();

    let (mut config, problem) = Config::new(&original, &original);
    assert_eq!(problem, None);
    assert_eq!(config.download_dir(), std::path::PathBuf::from("downloads"));
    config.max_workers = 4;
    config.download_dir = Some("media/Live — Köln".into());
    config.save(&original.join(super::CONFIG_FILE)).unwrap();

    use crate::session::persistence::{self, DownloadSessionRecord, SESSION_FILE};

    let records = [DownloadSessionRecord {
        source_url: "https://mega.nz/file/QaUz1JqS#key".to_string(),
        node_handle: "QaUz1JqS".to_string(),
        output_root: config.download_dir.clone(),
        destination_dir: "Concert recordings".into(),
        file_name: Some("Encore.flac".to_string()),
        expected_size: 2_097_152,
        stopped: None,
    }];
    persistence::store(&original.join(SESSION_FILE), &records).unwrap();
    std::fs::rename(&original, &moved).unwrap();

    let (config, problem) = Config::new(&moved, &moved);
    assert_eq!(problem, None);
    assert_eq!(config.max_workers, 4);
    assert_eq!(
        config.download_dir(),
        std::path::PathBuf::from("media/Live — Köln")
    );
    assert_eq!(
        persistence::load_from(&moved.join(SESSION_FILE)).unwrap(),
        records
    );
}

use super::{test_helpers::*, *};

#[test]
fn show_config_renders_the_resolved_document() {
    let (_dir, path) = write_valid_config();
    let yaml = show_config(&path).expect("should succeed");
    assert!(yaml.contains("home"), "got: {yaml}");
    assert!(yaml.contains(HOME), "got: {yaml}");
    assert!(yaml.contains(SANDBOX_MODE), "got: {yaml}");
}

#[test]
fn show_config_output_parses_back_into_the_same_settings() {
    let (_dir, path) = write_valid_config();
    let yaml = show_config(&path).expect("should succeed");
    let dir = tempfile::tempdir().expect("create temp dir");
    let roundtrip = dir.path().join("roundtrip.yaml");
    std::fs::write(&roundtrip, &yaml).expect("write roundtrip config");
    let reparsed = load_and_parse_config(roundtrip.to_str().expect("path"))
        .expect("should reparse and revalidate");
    assert_eq!(reparsed.pm3.home, HOME);
    assert_eq!(reparsed.pm3.kill_timeout_ms, KILL_TIMEOUT_MS);
}

#[test]
fn show_config_reports_a_missing_file() {
    let err = show_config("/nonexistent/config.yaml")
        .unwrap_err()
        .to_string();
    assert!(err.contains("config file"), "got: {err}");
}

#[test]
fn show_config_rejects_an_incomplete_document() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let path = dir.path().join("bad.yaml");
    std::fs::write(&path, "pm3:\n  home: /tmp/pm3\n").expect("write");
    assert!(show_config(path.to_str().expect("path")).is_err());
}

#[test]
fn load_config_file_keeps_the_source_text_unsubstituted() {
    let (_dir, path) = write_valid_config();
    let loaded = load_config_file(&path).expect("should succeed");
    assert_eq!(
        loaded.source,
        std::fs::read_to_string(&path).expect("read the source back")
    );
}

#[test]
fn load_and_parse_config_accepts_a_valid_file() {
    let (_dir, path) = write_valid_config();
    let cfg = load_and_parse_config(&path).expect("should succeed");
    assert_eq!(cfg.pm3.home, HOME);
}

#[test]
fn load_and_parse_config_reports_a_missing_file() {
    assert!(load_and_parse_config("/nonexistent/config.yaml").is_err());
}

#[test]
fn parse_config_defaults_the_settings_a_config_written_before_them_lacks() {
    let yaml = valid_yaml();
    let kept: Vec<&str> = yaml
        .lines()
        .filter(|line| {
            let key = line.trim_start();
            !key.starts_with("log_read_max_bytes") && !key.starts_with("liveness_")
        })
        .collect();
    let older = kept.join("\n");
    assert!(!older.contains("log_read_max_bytes"), "got: {older}");
    assert!(!older.contains("liveness_"), "got: {older}");

    let cfg = parse_config(&older).expect("an older config must still start the daemon");

    assert_eq!(
        cfg.pm3.log_read_max_bytes,
        crate::config::schema::DEFAULT_LOG_READ_MAX_BYTES
    );
    assert_eq!(cfg.pm3.liveness_poll_interval_ms, 30000);
    assert_eq!(cfg.pm3.liveness_failure_threshold, 3);
    assert_eq!(cfg.pm3.notify, crate::NotifyConfig::default());
    assert!(validate_config(&cfg).is_ok());
}

#[test]
fn a_config_written_before_the_otlp_export_keeps_it_off() {
    let cfg = parse_config(&valid_yaml()).expect("an older config must still start the daemon");
    assert_eq!(
        cfg.telemetry.http_known_methods,
        crate::config::schema::default_http_known_methods()
    );
    assert_eq!(cfg.telemetry.otlp, crate::OtlpConfig::default());
    assert_eq!(cfg.telemetry.otlp.endpoint, "");
}

#[test]
fn a_config_that_only_names_the_endpoint_keeps_the_default_budgets() {
    let yaml = format!(
        "{}  otlp:\n    endpoint: \"http://localhost:4318\"\n",
        valid_yaml()
    );
    let otlp = parse_config(&yaml).expect("should parse").telemetry.otlp;
    assert_eq!(
        otlp,
        crate::OtlpConfig {
            endpoint: "http://localhost:4318".to_string(),
            ..crate::OtlpConfig::default()
        }
    );
}

#[test]
fn a_signal_section_overrides_only_what_it_names() {
    let yaml = format!(
        "{}  otlp:\n    endpoint: \"http://localhost:4318\"\n    metrics:\n      endpoint: \"\"\n    logs:\n      timeout_ms: 60000\n",
        valid_yaml()
    );
    let cfg = parse_config(&yaml).expect("should parse");
    assert_eq!(cfg.telemetry.otlp.logs.timeout_ms, Some(60000));
    assert_eq!(cfg.telemetry.otlp.logs.endpoint, None);
    assert_eq!(cfg.telemetry.otlp.metrics.endpoint.as_deref(), Some(""));
    let shown = serde_yaml2::to_string(&cfg).expect("should render");
    let again = parse_config(&shown).expect("the rendered config should parse");
    assert_eq!(again.telemetry.otlp, cfg.telemetry.otlp);
}

#[test]
fn the_embedded_config_spells_out_the_otlp_defaults() {
    let cfg = parse_config(crate::DEFAULT_CONFIG).expect("the embedded config should parse");
    assert!(crate::DEFAULT_CONFIG.contains("  otlp:\n"));
    assert_eq!(cfg.telemetry.otlp, crate::OtlpConfig::default());
    assert_eq!(
        cfg.telemetry.http_known_methods,
        crate::config::schema::default_http_known_methods()
    );
}

#[test]
fn the_embedded_config_spells_out_the_notify_defaults() {
    let resolved = crate::config::substitute_env_vars(crate::DEFAULT_CONFIG).expect("substitute");

    let cfg = parse_config(&resolved).expect("the embedded config should parse");

    assert_eq!(cfg.pm3.notify, crate::NotifyConfig::default());
}

#[test]
fn parse_config_reads_every_pm3_setting() {
    let cfg = parse_config(&valid_yaml()).expect("should parse");
    assert_eq!(cfg.pm3.home, HOME);
    assert_eq!(cfg.pm3.kill_timeout_ms, KILL_TIMEOUT_MS);
    assert_eq!(cfg.pm3.start_timeout_ms, 5000);
    assert_eq!(cfg.pm3.drain_timeout_secs, 5);
    assert_eq!(cfg.pm3.daemon_poll_interval_ms, 50);
    assert_eq!(cfg.pm3.restart.min_uptime_ms, 1000);
    assert_eq!(cfg.pm3.restart.max_restarts, 15);
    assert_eq!(cfg.pm3.restart.restart_delay_ms, 0);
    assert_eq!(cfg.pm3.sandbox.mode, SANDBOX_MODE);
    assert!(!cfg.pm3.sandbox.network);
    assert!(!cfg.pm3.service.wait_for_network);
    assert_eq!(cfg.telemetry.service_name, "pm3");
}

#[test]
fn parse_config_reads_an_opted_in_network_wait() {
    let yaml = valid_yaml().replace("wait_for_network: false", "wait_for_network: true");
    let cfg = parse_config(&yaml).expect("should parse");
    assert!(cfg.pm3.service.wait_for_network);
}

#[test]
fn parse_config_rejects_broken_yaml() {
    let err = parse_config("{{invalid yaml").unwrap_err().to_string();
    assert!(err.contains("cannot parse config"), "got: {err}");
}

#[test]
fn parse_config_rejects_a_document_without_the_pm3_section() {
    assert!(parse_config(&telemetry_section("info")).is_err());
}

#[test]
fn parse_config_rejects_a_document_without_telemetry() {
    let yaml = pm3_section(HOME, KILL_TIMEOUT_MS, SANDBOX_MODE);
    assert!(parse_config(&yaml).is_err());
}

#[test]
fn load_and_parse_config_rejects_an_invalid_sandbox_mode() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let path = dir.path().join("config.yaml");
    let yaml = format!(
        "{}{}",
        pm3_section(HOME, KILL_TIMEOUT_MS, "yolo"),
        telemetry_section("info"),
    );
    std::fs::write(&path, yaml).expect("write config");
    let err = load_and_parse_config(path.to_str().expect("path"))
        .unwrap_err()
        .to_string();
    assert!(err.contains("pm3.sandbox.mode"), "got: {err}");
}

#[test]
fn load_and_parse_config_reports_an_unresolvable_placeholder() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let path = dir.path().join("config.yaml");
    let yaml = format!(
        "{}{}",
        pm3_section("${PM3_TEST_UNSET_HOME}", KILL_TIMEOUT_MS, SANDBOX_MODE),
        telemetry_section("info"),
    );
    std::fs::write(&path, yaml).expect("write config");
    let err = load_and_parse_config(path.to_str().expect("path"))
        .unwrap_err()
        .to_string();
    assert!(err.contains("PM3_TEST_UNSET_HOME"), "got: {err}");
}

#[test]
fn check_config_confirms_a_valid_file() {
    let (_dir, path) = write_valid_config();
    let message = check_config(&path).expect("should succeed");
    assert!(message.contains(&path), "got: {message}");
}

#[test]
fn check_config_reports_an_invalid_file() {
    assert!(check_config("/nonexistent/config.yaml").is_err());
}

#[test]
fn environment_placeholders_are_substituted_before_parsing() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let path = dir.path().join("config.yaml");
    let yaml = format!(
        "{}{}",
        pm3_section(
            "${PM3_TEST_HOME:-/tmp/pm3-default}",
            KILL_TIMEOUT_MS,
            SANDBOX_MODE
        ),
        telemetry_section("info"),
    );
    std::fs::write(&path, yaml).expect("write config");
    let cfg = load_and_parse_config(path.to_str().expect("path")).expect("should succeed");
    assert_eq!(cfg.pm3.home, "/tmp/pm3-default");
}

#[test]
fn parse_config_derives_the_roots_of_a_config_written_before_they_existed() {
    let yaml = format!(
        "{}{}",
        pm3_section("/srv/pm3", 1600, "workspace-write"),
        telemetry_section("info"),
    );
    let parsed = parse_config(&yaml).expect("an older config still parses");
    assert!(
        parsed.pm3.state_dir.is_empty(),
        "pm3 derives the state root"
    );
    assert!(
        parsed.pm3.runtime_dir.is_empty(),
        "pm3 derives the runtime root"
    );
    assert!(parsed.pm3.data_dir.is_empty(), "pm3 derives the data root");
}

#[test]
fn parsing_keeps_a_forward_slash_home_as_written() {
    let config = parse_config(&valid_yaml()).expect("should parse");
    assert_eq!(config.pm3.home, HOME);
    assert_eq!(config.pm3.cfg_dir, format!("{HOME}/service"));
}

#[cfg(windows)]
#[test]
fn parsing_turns_every_windows_root_into_forward_slashes() {
    let yaml = format!(
        "{}{}",
        pm3_section(r"C:\srv\pm3", KILL_TIMEOUT_MS, SANDBOX_MODE),
        telemetry_section("info"),
    )
    .replace(
        "  search_path:",
        "  state_dir: 'C:\\srv\\state'\n  runtime_dir: 'C:\\srv\\run'\n  data_dir: 'C:\\srv\\data'\n  search_path:",
    );
    let pm3 = parse_config(&yaml).expect("should parse").pm3;
    assert_eq!(
        [
            pm3.home,
            pm3.cfg_dir,
            pm3.state_dir,
            pm3.runtime_dir,
            pm3.data_dir
        ],
        [
            "C:/srv/pm3",
            "C:/srv/pm3/service",
            "C:/srv/state",
            "C:/srv/run",
            "C:/srv/data"
        ]
    );
}

#[test]
fn a_config_without_host_tool_paths_keeps_the_classic_locations() {
    let cfg = parse_config(&valid_yaml()).expect("should parse");
    assert_eq!(cfg.pm3.kill_path, "/bin/kill");
    assert_eq!(cfg.pm3.ps_path, "/bin/ps");
}

#[test]
fn the_embedded_config_spells_out_the_host_tool_paths() {
    let resolved = crate::config::substitute_env_vars(crate::DEFAULT_CONFIG).expect("substitute");
    let cfg = parse_config(&resolved).expect("the embedded config should parse");
    assert_eq!(cfg.pm3.kill_path, "/bin/kill");
    assert_eq!(cfg.pm3.ps_path, "/bin/ps");
}

#[test]
fn a_config_without_a_resolve_concurrency_resolves_four_at_a_time() {
    let cfg = parse_config(&valid_yaml()).expect("should parse");
    assert_eq!(cfg.pm3.spec_resolve_concurrency, 4);
}

#[test]
fn a_config_without_a_timer_recheck_rechecks_every_thirty_seconds() {
    let cfg = parse_config(&valid_yaml()).expect("should parse");
    assert_eq!(cfg.pm3.timer_recheck_ms, 30000);
}

#[test]
fn the_embedded_config_spells_out_the_timer_recheck() {
    let resolved = crate::config::substitute_env_vars(crate::DEFAULT_CONFIG).expect("substitute");
    let cfg = parse_config(&resolved).expect("the embedded config should parse");
    assert_eq!(cfg.pm3.timer_recheck_ms, 30000);
}

#[test]
fn the_embedded_config_rotates_service_logs_past_a_hundred_mebibytes() {
    let resolved = crate::config::substitute_env_vars(crate::DEFAULT_CONFIG).expect("substitute");
    let cfg = parse_config(&resolved).expect("the embedded config should parse");
    assert_eq!(cfg.pm3.log_rotate_max_bytes, 100 * 1024 * 1024);
}

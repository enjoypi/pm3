use super::*;
use crate::OtlpConfig;

const LOCAL_ENDPOINT: &str = "http://localhost:4318/v1/logs";

fn verdict(otlp: OtlpConfig) -> Result<(), ConfigError> {
    let mut cfg = valid_config();
    cfg.telemetry.otlp = otlp;
    validate_config(&cfg)
}

fn endpoint(raw: &str) -> Result<(), ConfigError> {
    verdict(OtlpConfig {
        endpoint: raw.to_string(),
        ..OtlpConfig::default()
    })
}

#[test]
fn an_empty_endpoint_turns_the_export_off() {
    endpoint("").expect("an empty endpoint is the default");
}

#[test]
fn a_plain_http_endpoint_is_accepted() {
    for accepted in [
        LOCAL_ENDPOINT,
        "http://127.0.0.1:4318/v1/logs",
        "http://[::1]:4318/v1/logs",
    ] {
        endpoint(accepted).expect("a plain http url is accepted");
    }
}

#[test]
fn an_endpoint_pm3_cannot_post_to_is_rejected() {
    for refused in [
        "https://localhost:4318/v1/logs",
        "localhost:4318",
        "http://:4318/v1/logs",
        "http://local host/v1/logs",
        "/v1/logs",
    ] {
        let err = endpoint(refused).unwrap_err();
        assert!(
            matches!(&err, ConfigError::InvalidOtlpEndpoint(named) if named == refused),
            "got: {err}"
        );
    }
}

#[test]
fn a_zero_export_budget_is_rejected() {
    let err = verdict(OtlpConfig {
        timeout_ms: 0,
        ..OtlpConfig::default()
    })
    .unwrap_err()
    .to_string();
    assert!(err.contains("telemetry.otlp.timeout_ms"), "got: {err}");
}

#[test]
fn a_zero_flush_budget_is_rejected() {
    let err = verdict(OtlpConfig {
        flush_timeout_ms: 0,
        ..OtlpConfig::default()
    })
    .unwrap_err()
    .to_string();
    assert!(
        err.contains("telemetry.otlp.flush_timeout_ms"),
        "got: {err}"
    );
}

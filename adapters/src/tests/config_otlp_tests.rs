use super::*;

const COLLECTOR: &str = "http://localhost:4318";

fn based_on(endpoint: &str) -> OtlpConfig {
    OtlpConfig {
        endpoint: endpoint.to_string(),
        ..OtlpConfig::default()
    }
}

fn refusal(otlp: &OtlpConfig) -> String {
    validate_otlp_config(otlp).unwrap_err().to_string()
}

#[test]
fn the_defaults_follow_the_otlp_exporter_specification() {
    let otlp = OtlpConfig::default();
    validate_otlp_config(&otlp).expect("the defaults are valid");
    assert_eq!(otlp.timeout_ms, 10000);
    assert_eq!(otlp.max_request_bytes, 67_108_864);
    assert_eq!(otlp.max_response_bytes, 4_194_304);
    assert_eq!(otlp.protocol, "http/protobuf");
    assert_eq!(otlp.temporality, "cumulative");
    assert_eq!(otlp.histogram_aggregation, "explicit_bucket_histogram");
}

#[test]
fn an_empty_endpoint_turns_every_signal_off() {
    let otlp = OtlpConfig::default();
    assert!(otlp.is_off());
    for signal in OtlpSignal::ALL {
        assert_eq!(otlp.exporter(signal).endpoint, "", "got: {signal:?}");
    }
}

#[test]
fn a_base_endpoint_gains_the_path_of_each_signal() {
    for base in [COLLECTOR, "http://localhost:4318/"] {
        let otlp = based_on(base);
        assert!(!otlp.is_off());
        let urls = OtlpSignal::ALL.map(|signal| otlp.exporter(signal).endpoint);
        assert_eq!(
            urls,
            [
                "http://localhost:4318/v1/logs",
                "http://localhost:4318/v1/traces",
                "http://localhost:4318/v1/metrics",
            ],
            "got: {urls:?}"
        );
    }
}

#[test]
fn a_base_endpoint_keeps_its_own_path() {
    assert_eq!(
        based_on("https://collector.example/tenant/")
            .exporter(OtlpSignal::Logs)
            .endpoint,
        "https://collector.example/tenant/v1/logs"
    );
}

#[test]
fn a_signal_endpoint_is_used_as_is() {
    let otlp = OtlpConfig {
        metrics: OtlpOverrides {
            endpoint: Some("https://collector.example/custom/".to_string()),
            ..OtlpOverrides::default()
        },
        ..based_on(COLLECTOR)
    };
    assert_eq!(
        otlp.exporter(OtlpSignal::Metrics).endpoint,
        "https://collector.example/custom/"
    );
    assert_eq!(
        otlp.exporter(OtlpSignal::Traces).endpoint,
        "http://localhost:4318/v1/traces"
    );
}

#[test]
fn a_signal_can_be_turned_off_or_on_by_itself() {
    let silent = OtlpConfig {
        traces: OtlpOverrides {
            endpoint: Some(String::new()),
            ..OtlpOverrides::default()
        },
        ..based_on(COLLECTOR)
    };
    assert_eq!(silent.exporter(OtlpSignal::Traces).endpoint, "");
    let alone = OtlpConfig {
        logs: OtlpOverrides {
            endpoint: Some("http://localhost:4318/v1/logs".to_string()),
            ..OtlpOverrides::default()
        },
        ..OtlpConfig::default()
    };
    assert!(!alone.is_off());
}

#[test]
fn a_signal_overrides_every_shared_option() {
    let otlp = OtlpConfig {
        traces: OtlpOverrides {
            endpoint: Some("https://traces.example/in".to_string()),
            protocol: Some(OTLP_PROTOCOL_HTTP_PROTOBUF.to_string()),
            compression: Some(OTLP_COMPRESSION_GZIP.to_string()),
            certificate: Some("/etc/pm3/ca.pem".to_string()),
            client_key: Some("/etc/pm3/client.key".to_string()),
            client_certificate: Some("/etc/pm3/client.pem".to_string()),
            timeout_ms: Some(1),
            max_request_bytes: Some(2),
            max_response_bytes: Some(3),
        },
        ..based_on(COLLECTOR)
    };
    validate_otlp_config(&otlp).expect("every override is valid");
    assert_eq!(
        otlp.exporter(OtlpSignal::Traces),
        OtlpExporterConfig {
            endpoint: "https://traces.example/in".to_string(),
            protocol: "http/protobuf".to_string(),
            compression: "gzip".to_string(),
            certificate: "/etc/pm3/ca.pem".to_string(),
            client_key: "/etc/pm3/client.key".to_string(),
            client_certificate: "/etc/pm3/client.pem".to_string(),
            timeout_ms: 1,
            max_request_bytes: 2,
            max_response_bytes: 3,
        }
    );
    assert_eq!(otlp.exporter(OtlpSignal::Logs).timeout_ms, 10000);
}

#[test]
fn a_base_endpoint_that_already_names_a_signal_is_spotted() {
    for misplaced in [
        "http://localhost:4318/v1/logs",
        "http://localhost:4318/v1/traces/",
        "http://localhost:4318/tenant/v1/metrics",
    ] {
        assert!(based_on(misplaced).base_names_a_signal(), "{misplaced}");
    }
    assert!(!based_on(COLLECTOR).base_names_a_signal());
    assert!(!based_on("").base_names_a_signal());
}

#[test]
fn an_http_or_https_endpoint_is_accepted() {
    for accepted in [
        COLLECTOR,
        "http://[::1]:4318",
        "https://collector.example/tenant",
    ] {
        validate_otlp_config(&based_on(accepted)).expect("an http url is accepted");
    }
}

#[test]
fn an_endpoint_pm3_cannot_post_to_is_rejected() {
    for refused in [
        "ftp://localhost:4318",
        "localhost:4318",
        "http://:4318",
        "http://local host",
        "/v1/logs",
    ] {
        let err = refusal(&based_on(refused));
        assert!(
            err.contains(&format!("telemetry.otlp.endpoint {refused}")),
            "got: {err}"
        );
    }
}

#[test]
fn a_refused_signal_option_is_named_with_its_section() {
    let broken = |logs: OtlpOverrides| {
        refusal(&OtlpConfig {
            logs,
            ..based_on(COLLECTOR)
        })
    };
    let cases = [
        (
            OtlpOverrides {
                endpoint: Some("nowhere".to_string()),
                ..OtlpOverrides::default()
            },
            "telemetry.otlp.logs.endpoint nowhere",
        ),
        (
            OtlpOverrides {
                protocol: Some("grpc".to_string()),
                ..OtlpOverrides::default()
            },
            "telemetry.otlp.logs.protocol grpc: must be one of http/protobuf",
        ),
        (
            OtlpOverrides {
                compression: Some("zstd".to_string()),
                ..OtlpOverrides::default()
            },
            "telemetry.otlp.logs.compression zstd: must be one of none, gzip",
        ),
        (
            OtlpOverrides {
                timeout_ms: Some(0),
                ..OtlpOverrides::default()
            },
            "telemetry.otlp.logs.timeout_ms 0",
        ),
        (
            OtlpOverrides {
                max_request_bytes: Some(0),
                ..OtlpOverrides::default()
            },
            "telemetry.otlp.logs.max_request_bytes 0",
        ),
        (
            OtlpOverrides {
                max_response_bytes: Some(0),
                ..OtlpOverrides::default()
            },
            "telemetry.otlp.logs.max_response_bytes 0",
        ),
        (
            OtlpOverrides {
                client_key: Some("/etc/pm3/client.key".to_string()),
                ..OtlpOverrides::default()
            },
            "telemetry.otlp.logs.client_key without telemetry.otlp.logs.client_certificate",
        ),
    ];
    for (overrides, wanted) in cases {
        let err = broken(overrides);
        assert!(err.contains(wanted), "got: {err}");
    }
}

#[test]
fn a_refused_shared_option_is_named() {
    let cases = [
        (
            OtlpConfig {
                temporality: "sideways".to_string(),
                ..OtlpConfig::default()
            },
            "telemetry.otlp.temporality sideways: must be one of cumulative, delta, lowmemory",
        ),
        (
            OtlpConfig {
                histogram_aggregation: "sum".to_string(),
                ..OtlpConfig::default()
            },
            "telemetry.otlp.histogram_aggregation sum",
        ),
        (
            OtlpConfig {
                flush_timeout_ms: 0,
                ..OtlpConfig::default()
            },
            "telemetry.otlp.flush_timeout_ms 0",
        ),
        (
            OtlpConfig {
                metric_interval_ms: 0,
                ..OtlpConfig::default()
            },
            "telemetry.otlp.metric_interval_ms 0",
        ),
    ];
    for (otlp, wanted) in cases {
        let err = refusal(&otlp);
        assert!(err.contains(wanted), "got: {err}");
    }
}

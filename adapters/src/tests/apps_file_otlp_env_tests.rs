use super::*;
use crate::{config_sections::fixture_config, spec_sources::decryptor_in};

fn config() -> Pm3Config {
    fixture_config("/tmp/pm3-fixture", "workspace-write").pm3
}

fn write(root: &Path, name: &str, body: &str) {
    std::fs::write(root.join(name), body).expect("write the otlp environment file");
}

async fn headers_in(root: &Path) -> Result<OtlpHeaders, OtlpHeadersError> {
    load_otlp_headers(&config(), root, None).await
}

fn header(headers: &OtlpHeaders, signal: OtlpSignal, name: &str) -> Option<String> {
    headers
        .of(signal)
        .get(name)
        .map(|value| String::from_utf8_lossy(value.as_bytes()).into_owned())
}

#[tokio::test]
async fn a_missing_file_declares_no_headers() {
    let dir = tempfile::tempdir().expect("temp dir");
    let headers = headers_in(dir.path()).await.expect("nothing to read");
    assert_eq!(headers, OtlpHeaders::default());
    assert!(headers.of(OtlpSignal::Logs).is_empty());
}

#[tokio::test]
async fn shared_headers_reach_every_signal() {
    let dir = tempfile::tempdir().expect("temp dir");
    write(
        dir.path(),
        "pm3-otlp.env",
        "OTEL_EXPORTER_OTLP_HEADERS=\"x-tenant=home, authorization=Bearer%20abc,\"\nUNRELATED=x=y\n",
    );
    let headers = headers_in(dir.path()).await.expect("the headers parse");
    for signal in OtlpSignal::ALL {
        assert_eq!(
            header(&headers, signal, "authorization").as_deref(),
            Some("Bearer abc")
        );
        assert_eq!(
            header(&headers, signal, "x-tenant").as_deref(),
            Some("home")
        );
    }
}

#[tokio::test]
async fn signal_headers_replace_the_shared_ones() {
    let dir = tempfile::tempdir().expect("temp dir");
    write(
        dir.path(),
        "pm3-otlp.env",
        "OTEL_EXPORTER_OTLP_HEADERS=x-tenant=home\nOTEL_EXPORTER_OTLP_TRACES_HEADERS=x-team=ops\n",
    );
    let headers = headers_in(dir.path()).await.expect("the headers parse");
    assert_eq!(header(&headers, OtlpSignal::Traces, "x-tenant"), None);
    assert_eq!(
        header(&headers, OtlpSignal::Traces, "x-team").as_deref(),
        Some("ops")
    );
    assert_eq!(
        header(&headers, OtlpSignal::Metrics, "x-tenant").as_deref(),
        Some("home")
    );
}

#[tokio::test]
async fn an_encrypted_value_wins_over_the_plain_one() {
    let dir = tempfile::tempdir().expect("temp dir");
    let mut config = config();
    decryptor_in(
        &mut config,
        dir.path(),
        "printf 'OTEL_EXPORTER_OTLP_HEADERS=x-key=sealed\\n'",
        "echo OTEL_EXPORTER_OTLP_HEADERS=x-key=sealed",
    );
    write(
        dir.path(),
        "pm3-otlp.env",
        "OTEL_EXPORTER_OTLP_HEADERS=x-key=plain\n",
    );
    write(dir.path(), "pm3-otlp.enc.yaml", "sops: {}\n");
    let headers = load_otlp_headers(&config, dir.path(), None)
        .await
        .expect("the decryptor hands over the headers");
    assert_eq!(
        header(&headers, OtlpSignal::Logs, "x-key").as_deref(),
        Some("sealed")
    );
}

#[tokio::test]
async fn a_header_value_never_shows_in_debug_output() {
    let dir = tempfile::tempdir().expect("temp dir");
    write(
        dir.path(),
        "pm3-otlp.env",
        "OTEL_EXPORTER_OTLP_HEADERS=authorization=hush\n",
    );
    let headers = headers_in(dir.path()).await.expect("the headers parse");
    let shown = format!("{headers:?}");
    assert!(!shown.contains("hush"), "got: {shown}");
}

#[tokio::test]
async fn a_malformed_header_is_refused_without_repeating_its_value() {
    for (malformed, secret) in [
        ("hush", "hush"),
        ("bad name=hush", "hush"),
        ("x-key=hush%0A", "hush"),
    ] {
        let dir = tempfile::tempdir().expect("temp dir");
        write(
            dir.path(),
            "pm3-otlp.env",
            &format!("OTEL_EXPORTER_OTLP_LOGS_HEADERS=\"{malformed}\"\n"),
        );
        let err = headers_in(dir.path()).await.unwrap_err().to_string();
        assert!(
            err.contains("OTEL_EXPORTER_OTLP_LOGS_HEADERS"),
            "got: {err}"
        );
        assert!(!err.contains(secret), "got: {err}");
    }
}

#[tokio::test]
async fn an_encrypted_file_without_an_identity_is_reported() {
    let dir = tempfile::tempdir().expect("temp dir");
    write(dir.path(), "pm3-otlp.enc.yaml", "sops: {}\n");
    let err = headers_in(dir.path()).await.unwrap_err();
    assert!(
        matches!(&err, OtlpHeadersError::Sealed { path } if path.ends_with("pm3-otlp.enc.yaml")),
        "got: {err}"
    );
    assert!(err.to_string().contains("pm3.sops_identity_file"));
}

#[tokio::test]
async fn a_refusing_decryptor_is_reported() {
    let dir = tempfile::tempdir().expect("temp dir");
    let mut config = config();
    decryptor_in(&mut config, dir.path(), "exit 3", "exit /b 3");
    write(dir.path(), "pm3-otlp.enc.yaml", "sops: {}\n");
    let err = load_otlp_headers(&config, dir.path(), None)
        .await
        .unwrap_err();
    assert!(
        matches!(
            &err,
            OtlpHeadersError::Unreadable(AppsFileError::EncFile(_))
        ),
        "got: {err}"
    );
}

#[tokio::test]
async fn an_unparsable_file_is_reported() {
    let dir = tempfile::tempdir().expect("temp dir");
    write(dir.path(), "pm3-otlp.env", "OTEL_EXPORTER_OTLP_HEADERS\n");
    let err = headers_in(dir.path()).await.unwrap_err().to_string();
    assert!(err.contains("expected KEY=VALUE"), "got: {err}");
}

#[tokio::test]
async fn an_unparsable_decrypted_body_is_reported() {
    let dir = tempfile::tempdir().expect("temp dir");
    let mut config = config();
    decryptor_in(&mut config, dir.path(), "echo NOPE", "echo NOPE");
    write(dir.path(), "pm3-otlp.enc.yaml", "sops: {}\n");
    let err = load_otlp_headers(&config, dir.path(), None)
        .await
        .unwrap_err()
        .to_string();
    assert!(err.contains("expected KEY=VALUE"), "got: {err}");
}

#[tokio::test]
async fn an_unparsable_shared_environment_stops_the_decryption() {
    let dir = tempfile::tempdir().expect("temp dir");
    write(dir.path(), "pm3-otlp.enc.yaml", "sops: {}\n");
    write(dir.path(), "pm3.env", "TZ\n");
    let err = headers_in(dir.path()).await.unwrap_err().to_string();
    assert!(err.contains("expected KEY=VALUE"), "got: {err}");
}

#[tokio::test]
async fn an_unreachable_encrypted_file_is_reported() {
    let dir = tempfile::tempdir().expect("temp dir");
    let blocker = dir.path().join("blocker");
    std::fs::write(&blocker, "").expect("write a plain file");
    let err = secret_values(&config(), dir.path(), &blocker.join("pm3-otlp"), None)
        .await
        .unwrap_err();
    assert!(
        matches!(
            &err,
            OtlpHeadersError::Unreadable(AppsFileError::EncFile(_))
        ),
        "got: {err}"
    );
}

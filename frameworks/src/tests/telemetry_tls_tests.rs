use super::*;
use crate::telemetry::test_helpers::exporter_config;

fn refused(certificate: &str, client_certificate: &str, client_key: &str) -> String {
    let mut exporter = exporter_config("https://127.0.0.1:4318");
    exporter.certificate = certificate.to_string();
    exporter.client_certificate = client_certificate.to_string();
    exporter.client_key = client_key.to_string();
    tls_config(&exporter).unwrap_err().to_string()
}

fn pem_file(dir: &tempfile::TempDir, content: &str) -> String {
    let path = dir.path().join("broken.pem");
    std::fs::write(&path, content).expect("write a pem file");
    path.to_string_lossy().into_owned()
}

#[test]
fn a_file_that_cannot_be_read_is_refused() {
    let reason = refused("/nonexistent/ca.pem", "", "");
    assert!(
        reason.starts_with("cannot read '/nonexistent/ca.pem'"),
        "got: {reason}"
    );
}

#[test]
fn a_file_without_a_certificate_is_refused() {
    let dir = tempfile::tempdir().expect("temp dir");
    let empty = pem_file(&dir, "nothing to see\n");
    for reason in [refused(&empty, "", ""), refused("", &empty, &empty)] {
        assert!(reason.contains("holds no PEM certificate"), "got: {reason}");
    }
}

#[test]
fn a_malformed_pem_section_is_refused() {
    let dir = tempfile::tempdir().expect("temp dir");
    let broken = pem_file(&dir, "-----BEGIN CERTIFICATE-----\nMIIB\n");
    let reason = refused(&broken, "", "");
    assert!(reason.starts_with("cannot use '"), "got: {reason}");
}

#[cfg(unix)]
mod trust {
    use opentelemetry_http::{Bytes, Request};
    use ureq::http::HeaderMap;

    use super::*;
    use crate::{
        otlp_collector::{Collector, LOGS_PATH},
        otlp_tls::{Credentials, credentials_in, mutual_tls_collector},
        telemetry::transport::{Refusal, Transport},
    };

    const PATIENCE: std::time::Duration = std::time::Duration::from_secs(10);

    fn trusting(credentials: &Credentials) -> OtlpExporterConfig {
        let mut exporter = exporter_config("https://127.0.0.1:4318");
        exporter.certificate.clone_from(&credentials.authority);
        exporter
    }

    fn send(exporter: &OtlpExporterConfig, credentials: &Credentials) -> Result<(), Refusal> {
        let collector = mutual_tls_collector(credentials);
        transport(exporter)
            .post(&batch_for(&collector), PATIENCE)
            .map(|_reply| ())
    }

    fn transport(exporter: &OtlpExporterConfig) -> Transport {
        let tls = tls_config(exporter).expect("usable credentials");
        Transport::new(tls, HeaderMap::new(), exporter.max_response_bytes)
    }

    fn batch_for(collector: &Collector) -> Request<Bytes> {
        Request::post(format!("{}{LOGS_PATH}", collector.endpoint))
            .body(Bytes::from_static(b"batch"))
            .expect("a request")
    }

    #[test]
    fn a_private_authority_and_a_client_identity_open_the_collector() {
        let dir = tempfile::tempdir().expect("temp dir");
        let credentials = credentials_in(dir.path());
        let mut exporter = trusting(&credentials);
        exporter
            .client_certificate
            .clone_from(&credentials.client_certificate);
        exporter.client_key.clone_from(&credentials.client_key);
        send(&exporter, &credentials).expect("both sides trust each other");
    }

    #[test]
    fn a_collector_that_wants_a_client_identity_refuses_a_stranger() {
        let dir = tempfile::tempdir().expect("temp dir");
        let credentials = credentials_in(dir.path());
        send(&trusting(&credentials), &credentials).unwrap_err();
    }

    #[test]
    fn a_collector_signed_by_an_unknown_authority_is_refused() {
        let dir = tempfile::tempdir().expect("temp dir");
        let credentials = credentials_in(dir.path());
        let exporter = exporter_config("https://127.0.0.1:4318");
        let refusal = send(&exporter, &credentials).unwrap_err();
        assert!(refusal.reason.contains("certificate"), "got: {refusal}");
    }

    #[test]
    fn a_key_that_does_not_fit_its_certificate_is_refused() {
        let dir = tempfile::tempdir().expect("temp dir");
        let credentials = credentials_in(dir.path());
        let reason = refused(
            "",
            &credentials.client_certificate,
            &credentials.stranger_key,
        );
        assert!(reason.contains("stranger.key"), "got: {reason}");
    }

    #[test]
    fn a_key_file_that_holds_no_key_is_refused() {
        let dir = tempfile::tempdir().expect("temp dir");
        let credentials = credentials_in(dir.path());
        let certificate = &credentials.client_certificate;
        let reason = refused("", certificate, certificate);
        assert!(reason.contains("holds no PEM private key"), "got: {reason}");
        let missing = refused("", certificate, "/nonexistent/client.key");
        assert!(missing.starts_with("cannot read"), "got: {missing}");
    }

    #[test]
    fn a_key_file_that_holds_garbage_is_refused() {
        let dir = tempfile::tempdir().expect("temp dir");
        let credentials = credentials_in(dir.path());
        let garbage = pem_file(
            &dir,
            "-----BEGIN PRIVATE KEY-----\nAAAA\n-----END PRIVATE KEY-----\n",
        );
        let reason = refused("", &credentials.client_certificate, &garbage);
        assert!(reason.starts_with("cannot use '"), "got: {reason}");
    }

    #[test]
    fn one_file_may_hold_both_the_key_and_its_certificate() {
        let dir = tempfile::tempdir().expect("temp dir");
        let credentials = credentials_in(dir.path());
        let read = |path: &str| std::fs::read_to_string(path).expect("read a pem file");
        let identity = [
            read(&credentials.client_key),
            read(&credentials.client_certificate),
        ]
        .concat();
        let mut exporter = trusting(&credentials);
        exporter.client_certificate = pem_file(&dir, &identity);
        exporter.client_key = exporter.client_certificate.clone();
        send(&exporter, &credentials).expect("both sides trust each other");
    }

    #[test]
    fn an_authority_that_is_not_a_certificate_is_refused() {
        let dir = tempfile::tempdir().expect("temp dir");
        let hollow = pem_file(
            &dir,
            "-----BEGIN CERTIFICATE-----\nAAAA\n-----END CERTIFICATE-----\n",
        );
        let reason = refused(&hollow, "", "");
        assert!(reason.starts_with("cannot use '"), "got: {reason}");
    }
}

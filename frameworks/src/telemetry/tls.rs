use std::path::PathBuf;

use adapters::OtlpExporterConfig;
use thiserror::Error;
use ureq::tls::{Certificate, ClientCert, PemItem, PrivateKey, RootCerts, TlsConfig, parse_pem};

#[derive(Debug, Error)]
pub enum TlsError {
    #[error("cannot read '{path}': {source}", path = path.display())]
    Unreadable {
        path: PathBuf,
        source: std::io::Error,
    },

    #[error("cannot use '{path}': {reason}", path = path.display())]
    Unusable { path: PathBuf, reason: String },
}

pub fn tls_config(exporter: &OtlpExporterConfig) -> Result<TlsConfig, TlsError> {
    let roots = trusted_roots(&exporter.certificate)?;
    let identity = client_identity(&exporter.client_certificate, &exporter.client_key)?;
    Ok(platform::builder()
        .root_certs(roots)
        .client_cert(identity)
        .build())
}

fn trusted_roots(path: &str) -> Result<RootCerts, TlsError> {
    if path.is_empty() {
        return Ok(RootCerts::WebPki);
    }
    let certificates = certificates_in(path)?;
    platform::check_roots(&certificates).map_err(|reason| unusable(path, reason))?;
    Ok(RootCerts::from(certificates))
}

fn client_identity(certificate: &str, key: &str) -> Result<Option<ClientCert>, TlsError> {
    if certificate.is_empty() {
        return Ok(None);
    }
    let chain = certificates_in(certificate)?;
    let private_key = private_key_in(key)?;
    platform::check_identity(&chain, &private_key).map_err(|reason| unusable(key, reason))?;
    Ok(Some(ClientCert::new_with_certs(&chain, private_key)))
}

fn certificates_in(path: &str) -> Result<Vec<Certificate<'static>>, TlsError> {
    let mut certificates = Vec::new();
    for item in items_in(path)? {
        if let PemItem::Certificate(certificate) = item {
            certificates.push(certificate);
        }
    }
    if certificates.is_empty() {
        return Err(unusable(path, "it holds no PEM certificate".to_string()));
    }
    Ok(certificates)
}

fn private_key_in(path: &str) -> Result<PrivateKey<'static>, TlsError> {
    for item in items_in(path)? {
        if let PemItem::PrivateKey(key) = item {
            return Ok(key);
        }
    }
    Err(unusable(path, "it holds no PEM private key".to_string()))
}

fn items_in(path: &str) -> Result<Vec<PemItem<'static>>, TlsError> {
    let pem = std::fs::read(path).map_err(|source| TlsError::Unreadable {
        path: PathBuf::from(path),
        source,
    })?;
    parse_pem(&pem)
        .collect::<Result<_, _>>()
        .map_err(|error| unusable(path, error.to_string()))
}

fn unusable(path: &str, reason: String) -> TlsError {
    TlsError::Unusable {
        path: PathBuf::from(path),
        reason,
    }
}

#[cfg(unix)]
mod platform {
    use std::sync::Arc;

    use rustls::{
        ClientConfig, ConfigBuilder, RootCertStore, WantsVerifier,
        crypto::{CryptoProvider, ring},
        pki_types::{CertificateDer, PrivateKeyDer},
    };
    use ureq::tls::{Certificate, PrivateKey, TlsConfig, TlsConfigBuilder, TlsProvider};

    pub fn builder() -> TlsConfigBuilder {
        TlsConfig::builder()
            .provider(TlsProvider::Rustls)
            .unversioned_rustls_crypto_provider(crypto())
    }

    pub fn check_roots(certificates: &[Certificate<'static>]) -> Result<(), String> {
        let mut store = RootCertStore::empty();
        for certificate in certificates {
            store
                .add(der(certificate))
                .map_err(|error| error.to_string())?;
        }
        Ok(())
    }

    pub fn check_identity(
        chain: &[Certificate<'static>],
        key: &PrivateKey<'static>,
    ) -> Result<(), String> {
        let key = PrivateKeyDer::try_from(key.der().to_vec())?;
        client_builder()
            .with_root_certificates(RootCertStore::empty())
            .with_client_auth_cert(chain.iter().map(der).collect(), key)
            .map(|_config| ())
            .map_err(|error| error.to_string())
    }

    fn client_builder() -> ConfigBuilder<ClientConfig, WantsVerifier> {
        ClientConfig::builder_with_provider(crypto())
            .with_safe_default_protocol_versions()
            .expect("internal error: ring supports the default protocol versions")
    }

    #[expect(
        deprecated,
        reason = "ring only lacks post-quantum key exchange, while aws-lc-rs would add a large C library to every build"
    )]
    fn crypto() -> Arc<CryptoProvider> {
        Arc::new(ring::default_provider())
    }

    fn der(certificate: &Certificate<'static>) -> CertificateDer<'static> {
        CertificateDer::from(certificate.der().to_vec())
    }
}

#[cfg(windows)]
mod platform {
    use ureq::tls::{Certificate, PrivateKey, TlsConfig, TlsConfigBuilder, TlsProvider};

    pub fn builder() -> TlsConfigBuilder {
        TlsConfig::builder().provider(TlsProvider::NativeTls)
    }

    #[expect(
        clippy::unnecessary_wraps,
        reason = "schannel checks a root when it first connects, so there is nothing to refuse up front"
    )]
    pub const fn check_roots(_certificates: &[Certificate<'static>]) -> Result<(), String> {
        Ok(())
    }

    #[expect(
        clippy::unnecessary_wraps,
        reason = "schannel checks an identity when it first connects, so there is nothing to refuse up front"
    )]
    pub const fn check_identity(
        _chain: &[Certificate<'static>],
        _key: &PrivateKey<'static>,
    ) -> Result<(), String> {
        Ok(())
    }
}

#[cfg(test)]
#[path = "../tests/telemetry_tls_tests.rs"]
mod tests;

use std::{net::TcpStream, path::Path, sync::Arc};

use rcgen::{BasicConstraints, Certificate, CertificateParams, CertifiedIssuer, IsCa, KeyPair};
use rustls::{
    RootCertStore, ServerConfig, ServerConnection, StreamOwned,
    crypto::{CryptoProvider, ring},
    pki_types::PrivateKeyDer,
    server::WebPkiClientVerifier,
};

use super::otlp_collector::{Collector, Connection, accepted};

const COLLECTOR_ADDRESS: &str = "127.0.0.1";

pub struct Credentials {
    pub authority: String,
    pub client_certificate: String,
    pub client_key: String,
    pub stranger_key: String,
    pub server: Arc<ServerConfig>,
}

pub fn credentials_in(dir: &Path) -> Credentials {
    let mut params = CertificateParams::new(Vec::new()).expect("authority parameters");
    params.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
    let authority_key = KeyPair::generate().expect("the authority key");
    let authority = CertifiedIssuer::self_signed(params, authority_key).expect("the authority");
    let (certificate, key) = issue(&authority);
    let (client_certificate, client_key) = issue(&authority);
    let stranger = KeyPair::generate().expect("an unrelated key");
    let keep = |name: &str, pem: String| {
        let path = dir.join(name);
        std::fs::write(&path, pem).expect("write a pem file");
        path.to_string_lossy().into_owned()
    };
    Credentials {
        authority: keep("ca.pem", authority.pem()),
        client_certificate: keep("client.pem", client_certificate.pem()),
        client_key: keep("client.key", client_key.serialize_pem()),
        stranger_key: keep("stranger.key", stranger.serialize_pem()),
        server: Arc::new(server_config(&authority, &certificate, &key)),
    }
}

pub fn mutual_tls_collector(credentials: &Credentials) -> Collector {
    let config = Arc::clone(&credentials.server);
    let greet = move |stream: TcpStream| -> Box<dyn Connection> {
        let session = ServerConnection::new(Arc::clone(&config)).expect("a tls session");
        Box::new(StreamOwned::new(session, stream))
    };
    Collector::greeting("https", Box::new(greet), vec![accepted()])
}

fn issue(authority: &CertifiedIssuer<'_, KeyPair>) -> (Certificate, KeyPair) {
    let key = KeyPair::generate().expect("a leaf key");
    let certificate = CertificateParams::new(vec![COLLECTOR_ADDRESS.to_string()])
        .expect("leaf parameters")
        .signed_by(&key, authority)
        .expect("a leaf certificate");
    (certificate, key)
}

fn server_config(
    authority: &CertifiedIssuer<'_, KeyPair>,
    certificate: &Certificate,
    key: &KeyPair,
) -> ServerConfig {
    let mut clients = RootCertStore::empty();
    clients
        .add(authority.as_ref().der().clone())
        .expect("trust the authority");
    let verifier = WebPkiClientVerifier::builder_with_provider(Arc::new(clients), crypto())
        .build()
        .expect("a client verifier");
    let key = PrivateKeyDer::try_from(key.serialize_der()).expect("a der key");
    ServerConfig::builder_with_provider(crypto())
        .with_safe_default_protocol_versions()
        .expect("protocol versions")
        .with_client_cert_verifier(verifier)
        .with_single_cert(vec![certificate.der().clone()], key)
        .expect("a server identity")
}

#[expect(deprecated, reason = "the production code uses the same provider")]
fn crypto() -> Arc<CryptoProvider> {
    Arc::new(ring::default_provider())
}

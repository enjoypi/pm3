use std::path::Path;

use axum::http::{HeaderMap, HeaderName, HeaderValue};
use percent_encoding::percent_decode_str;
use thiserror::Error;

use super::{
    enc_file::{ENC_FILE_SUFFIX, enc_file_present, open_declared},
    env_file::parse_env_text,
    file::AppsFileError,
    global_env::{GLOBAL_ENV_STEM, decryptor_env, plain_values, scoped},
};
use crate::config::{OtlpSignal, Pm3Config};

const OTLP_ENV_STEM: &str = "pm3-otlp";
const SHARED_HEADERS_KEY: &str = "OTEL_EXPORTER_OTLP_HEADERS";

#[derive(Debug, Error)]
pub enum OtlpHeadersError {
    #[error(transparent)]
    Unreadable(#[from] AppsFileError),

    #[error(
        "cannot open '{path}': pm3.sops_identity_file names no identity that decrypts it, so the otlp headers stay unknown"
    )]
    Sealed { path: String },

    #[error("cannot read {key}: expected name=value pairs separated by commas")]
    Malformed { key: String },
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct OtlpHeaders {
    declared: Vec<(String, HeaderMap)>,
}

impl OtlpHeaders {
    #[must_use]
    pub fn of(&self, signal: OtlpSignal) -> HeaderMap {
        self.named(&signal_headers_key(signal))
            .or_else(|| self.named(SHARED_HEADERS_KEY))
            .cloned()
            .unwrap_or_default()
    }

    fn named(&self, wanted: &str) -> Option<&HeaderMap> {
        self.declared
            .iter()
            .rfind(|(key, _headers)| key == wanted)
            .map(|(_key, headers)| headers)
    }
}

pub async fn load_otlp_headers(
    config: &Pm3Config,
    config_root: &Path,
    home: Option<&str>,
) -> Result<OtlpHeaders, OtlpHeadersError> {
    let stem = config_root.join(OTLP_ENV_STEM);
    let mut values = plain_values(&stem, home).await?;
    values.extend(secret_values(config, config_root, &stem, home).await?);
    let mut declared = Vec::new();
    for (key, value) in values {
        if is_headers_key(&key) {
            declared.push((key.clone(), parse_headers(&key, &value)?));
        }
    }
    Ok(OtlpHeaders { declared })
}

async fn secret_values(
    config: &Pm3Config,
    config_root: &Path,
    stem: &Path,
    home: Option<&str>,
) -> Result<Vec<(String, String)>, OtlpHeadersError> {
    let path = stem.with_extension(ENC_FILE_SUFFIX);
    if !enc_file_present(&path).await.map_err(AppsFileError::from)? {
        return Ok(Vec::new());
    }
    let shared = plain_values(&config_root.join(GLOBAL_ENV_STEM), home).await?;
    let extra = decryptor_env(&scoped(&shared, usecases::EnvScope::Global));
    let shown = path.to_string_lossy().into_owned();
    let Some(body) = open_declared(config, &path, &extra)
        .await
        .map_err(AppsFileError::from)?
    else {
        return Err(OtlpHeadersError::Sealed { path: shown });
    };
    Ok(parse_env_text(&shown, home, &body).map_err(AppsFileError::from)?)
}

fn signal_headers_key(signal: OtlpSignal) -> String {
    format!(
        "OTEL_EXPORTER_OTLP_{}_HEADERS",
        signal.as_str().to_uppercase()
    )
}

fn is_headers_key(key: &str) -> bool {
    key == SHARED_HEADERS_KEY
        || OtlpSignal::ALL
            .iter()
            .any(|signal| key == signal_headers_key(*signal))
}

fn parse_headers(key: &str, pairs: &str) -> Result<HeaderMap, OtlpHeadersError> {
    let mut headers = HeaderMap::new();
    for pair in pairs.split(',').filter(|pair| !pair.trim().is_empty()) {
        let (name, value) = parse_header(pair).ok_or_else(|| OtlpHeadersError::Malformed {
            key: key.to_string(),
        })?;
        headers.insert(name, value);
    }
    Ok(headers)
}

fn parse_header(pair: &str) -> Option<(HeaderName, HeaderValue)> {
    let (declared, encoded) = pair.split_once('=')?;
    let name = HeaderName::from_bytes(declared.trim().as_bytes()).ok()?;
    let decoded: Vec<u8> = percent_decode_str(encoded.trim()).collect();
    let mut value = HeaderValue::from_bytes(&decoded).ok()?;
    value.set_sensitive(true);
    Some((name, value))
}

#[cfg(test)]
#[path = "../tests/apps_file_otlp_env_tests.rs"]
mod tests;

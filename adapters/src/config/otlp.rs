use axum::http::{Uri, uri::Scheme};
use serde::{Deserialize, Serialize};
use thiserror::Error;

pub const DEFAULT_OTLP_TIMEOUT_MS: u64 = 10000;
pub const DEFAULT_OTLP_FLUSH_TIMEOUT_MS: u64 = 2000;
pub const DEFAULT_OTLP_METRIC_INTERVAL_MS: u64 = 60000;
pub const DEFAULT_OTLP_MAX_REQUEST_BYTES: usize = 64 * 1024 * 1024;
pub const DEFAULT_OTLP_MAX_RESPONSE_BYTES: u64 = 4 * 1024 * 1024;

pub const OTLP_PROTOCOL_HTTP_PROTOBUF: &str = "http/protobuf";
pub const OTLP_COMPRESSION_NONE: &str = "none";
pub const OTLP_COMPRESSION_GZIP: &str = "gzip";
pub const OTLP_TEMPORALITY_CUMULATIVE: &str = "cumulative";
pub const OTLP_TEMPORALITY_DELTA: &str = "delta";
pub const OTLP_TEMPORALITY_LOW_MEMORY: &str = "lowmemory";
pub const OTLP_HISTOGRAM_EXPLICIT: &str = "explicit_bucket_histogram";
pub const OTLP_HISTOGRAM_EXPONENTIAL: &str = "base2_exponential_bucket_histogram";

const VALID_PROTOCOLS: &[&str] = &[OTLP_PROTOCOL_HTTP_PROTOBUF];
const VALID_COMPRESSIONS: &[&str] = &[OTLP_COMPRESSION_NONE, OTLP_COMPRESSION_GZIP];
const VALID_TEMPORALITIES: &[&str] = &[
    OTLP_TEMPORALITY_CUMULATIVE,
    OTLP_TEMPORALITY_DELTA,
    OTLP_TEMPORALITY_LOW_MEMORY,
];
const VALID_HISTOGRAMS: &[&str] = &[OTLP_HISTOGRAM_EXPLICIT, OTLP_HISTOGRAM_EXPONENTIAL];

#[derive(Debug, Error, Eq, PartialEq)]
pub enum OtlpConfigError {
    #[error(
        "cannot accept {field} {value}: must be an http:// or https:// url with a host, or be empty to turn the export off"
    )]
    Endpoint { field: String, value: String },

    #[error("cannot accept {field} {value}: must be one of {expected}")]
    Choice {
        field: String,
        value: String,
        expected: String,
    },

    #[error("cannot accept {field} 0: must be >= 1")]
    Zero { field: String },

    #[error(
        "cannot accept {section}.client_key without {section}.client_certificate or the other way round: mutual tls needs both"
    )]
    LoneClientCredential { section: String },
}

#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum OtlpSignal {
    Logs,
    Traces,
    Metrics,
}

impl OtlpSignal {
    pub const ALL: [Self; 3] = [Self::Logs, Self::Traces, Self::Metrics];

    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Logs => "logs",
            Self::Traces => "traces",
            Self::Metrics => "metrics",
        }
    }
}

#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(default)]
pub struct OtlpOverrides {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub endpoint: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub protocol: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub compression: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub certificate: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub client_key: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub client_certificate: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub timeout_ms: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_request_bytes: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_response_bytes: Option<u64>,
}

impl OtlpOverrides {
    fn is_unset(&self) -> bool {
        *self == Self::default()
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(default)]
pub struct OtlpConfig {
    pub endpoint: String,
    pub protocol: String,
    pub compression: String,
    pub certificate: String,
    pub client_key: String,
    pub client_certificate: String,
    pub timeout_ms: u64,
    pub max_request_bytes: usize,
    pub max_response_bytes: u64,
    pub flush_timeout_ms: u64,
    pub metric_interval_ms: u64,
    pub temporality: String,
    pub histogram_aggregation: String,
    #[serde(skip_serializing_if = "OtlpOverrides::is_unset")]
    pub logs: OtlpOverrides,
    #[serde(skip_serializing_if = "OtlpOverrides::is_unset")]
    pub traces: OtlpOverrides,
    #[serde(skip_serializing_if = "OtlpOverrides::is_unset")]
    pub metrics: OtlpOverrides,
}

impl Default for OtlpConfig {
    fn default() -> Self {
        Self {
            endpoint: String::new(),
            protocol: OTLP_PROTOCOL_HTTP_PROTOBUF.to_string(),
            compression: OTLP_COMPRESSION_NONE.to_string(),
            certificate: String::new(),
            client_key: String::new(),
            client_certificate: String::new(),
            timeout_ms: DEFAULT_OTLP_TIMEOUT_MS,
            max_request_bytes: DEFAULT_OTLP_MAX_REQUEST_BYTES,
            max_response_bytes: DEFAULT_OTLP_MAX_RESPONSE_BYTES,
            flush_timeout_ms: DEFAULT_OTLP_FLUSH_TIMEOUT_MS,
            metric_interval_ms: DEFAULT_OTLP_METRIC_INTERVAL_MS,
            temporality: OTLP_TEMPORALITY_CUMULATIVE.to_string(),
            histogram_aggregation: OTLP_HISTOGRAM_EXPLICIT.to_string(),
            logs: OtlpOverrides::default(),
            traces: OtlpOverrides::default(),
            metrics: OtlpOverrides::default(),
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct OtlpExporterConfig {
    pub endpoint: String,
    pub protocol: String,
    pub compression: String,
    pub certificate: String,
    pub client_key: String,
    pub client_certificate: String,
    pub timeout_ms: u64,
    pub max_request_bytes: usize,
    pub max_response_bytes: u64,
}

impl OtlpConfig {
    #[must_use]
    pub fn exporter(&self, signal: OtlpSignal) -> OtlpExporterConfig {
        let own = self.overrides(signal);
        OtlpExporterConfig {
            endpoint: own
                .endpoint
                .clone()
                .unwrap_or_else(|| signal_url(&self.endpoint, signal)),
            protocol: chosen(own.protocol.as_ref(), &self.protocol),
            compression: chosen(own.compression.as_ref(), &self.compression),
            certificate: chosen(own.certificate.as_ref(), &self.certificate),
            client_key: chosen(own.client_key.as_ref(), &self.client_key),
            client_certificate: chosen(own.client_certificate.as_ref(), &self.client_certificate),
            timeout_ms: own.timeout_ms.unwrap_or(self.timeout_ms),
            max_request_bytes: own.max_request_bytes.unwrap_or(self.max_request_bytes),
            max_response_bytes: own.max_response_bytes.unwrap_or(self.max_response_bytes),
        }
    }

    #[must_use]
    pub fn is_off(&self) -> bool {
        OtlpSignal::ALL
            .iter()
            .all(|signal| self.exporter(*signal).endpoint.is_empty())
    }

    #[must_use]
    pub fn base_names_a_signal(&self) -> bool {
        let base = self.endpoint.trim_end_matches('/');
        OtlpSignal::ALL
            .iter()
            .any(|signal| base.ends_with(&format!("/v1/{}", signal.as_str())))
    }

    const fn overrides(&self, signal: OtlpSignal) -> &OtlpOverrides {
        match signal {
            OtlpSignal::Logs => &self.logs,
            OtlpSignal::Traces => &self.traces,
            OtlpSignal::Metrics => &self.metrics,
        }
    }
}

fn chosen(own: Option<&String>, shared: &str) -> String {
    own.map_or_else(|| shared.to_string(), String::clone)
}

fn signal_url(base: &str, signal: OtlpSignal) -> String {
    if base.is_empty() {
        return String::new();
    }
    let slash = if base.ends_with('/') { "" } else { "/" };
    format!("{base}{slash}v1/{}", signal.as_str())
}

pub fn validate_otlp_config(otlp: &OtlpConfig) -> Result<(), OtlpConfigError> {
    require_choice(
        "telemetry.otlp.temporality",
        &otlp.temporality,
        VALID_TEMPORALITIES,
    )?;
    require_choice(
        "telemetry.otlp.histogram_aggregation",
        &otlp.histogram_aggregation,
        VALID_HISTOGRAMS,
    )?;
    require_positive("telemetry.otlp.flush_timeout_ms", otlp.flush_timeout_ms)?;
    require_positive("telemetry.otlp.metric_interval_ms", otlp.metric_interval_ms)?;
    require_url("telemetry.otlp.endpoint", &otlp.endpoint)?;
    for signal in OtlpSignal::ALL {
        validate_exporter(signal, &otlp.exporter(signal))?;
    }
    Ok(())
}

fn validate_exporter(
    signal: OtlpSignal,
    exporter: &OtlpExporterConfig,
) -> Result<(), OtlpConfigError> {
    let section = format!("telemetry.otlp.{}", signal.as_str());
    let field = |name: &str| format!("{section}.{name}");
    require_url(&field("endpoint"), &exporter.endpoint)?;
    require_choice(&field("protocol"), &exporter.protocol, VALID_PROTOCOLS)?;
    require_choice(
        &field("compression"),
        &exporter.compression,
        VALID_COMPRESSIONS,
    )?;
    require_positive(&field("timeout_ms"), exporter.timeout_ms)?;
    require_positive(
        &field("max_request_bytes"),
        exporter.max_request_bytes as u64,
    )?;
    require_positive(&field("max_response_bytes"), exporter.max_response_bytes)?;
    if exporter.client_key.is_empty() != exporter.client_certificate.is_empty() {
        return Err(OtlpConfigError::LoneClientCredential { section });
    }
    Ok(())
}

fn require_url(field: &str, value: &str) -> Result<(), OtlpConfigError> {
    if value.is_empty() || is_http_url(value) {
        return Ok(());
    }
    Err(OtlpConfigError::Endpoint {
        field: field.to_string(),
        value: value.to_string(),
    })
}

fn require_choice(field: &str, value: &str, allowed: &[&str]) -> Result<(), OtlpConfigError> {
    if allowed.contains(&value) {
        return Ok(());
    }
    Err(OtlpConfigError::Choice {
        field: field.to_string(),
        value: value.to_string(),
        expected: allowed.join(", "),
    })
}

fn require_positive(field: &str, value: u64) -> Result<(), OtlpConfigError> {
    if value > 0 {
        return Ok(());
    }
    Err(OtlpConfigError::Zero {
        field: field.to_string(),
    })
}

fn is_http_url(raw: &str) -> bool {
    raw.parse::<Uri>().is_ok_and(|url| {
        [Some(&Scheme::HTTP), Some(&Scheme::HTTPS)].contains(&url.scheme())
            && url.host().is_some_and(|host| !host.is_empty())
    })
}

#[cfg(test)]
#[path = "../tests/config_otlp_tests.rs"]
mod tests;

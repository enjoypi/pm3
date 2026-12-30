use std::{
    sync::{Arc, mpsc},
    time::{Duration, Instant},
};

use adapters::{
    OTLP_COMPRESSION_GZIP, OTLP_HISTOGRAM_EXPONENTIAL, OtlpConfig, OtlpExporterConfig, OtlpHeaders,
    OtlpHeadersError, OtlpSignal, TelemetryConfig,
};
use opentelemetry::{Context, InstrumentationScope, KeyValue};
use opentelemetry_otlp::{
    Compression, ExporterBuildError, LogExporter, MetricExporter, Protocol, RetryPolicy,
    SpanExporter, WithExportConfig, WithHttpConfig,
};
use opentelemetry_sdk::{
    Resource,
    error::{OTelSdkError, OTelSdkResult},
    logs::SdkLoggerProvider,
    metrics::{PeriodicReader, SdkMeterProvider},
    trace::SdkTracerProvider,
};
use thiserror::Error;
use uuid::Uuid;

use super::{
    aggregation::{exponential_histogram, temporality_named},
    courier::Courier,
    cutoff::Cutoff,
    stamp::Stamp,
    tls::{TlsError, tls_config},
    transport::Transport,
};

const SCOPE: &str = "pm3";
const SCHEMA_URL: &str = "https://opentelemetry.io/schemas/1.46.0";

#[derive(Debug, Error)]
pub enum ExportError {
    #[error(
        "cannot use telemetry.otlp.endpoint '{endpoint}': pm3 appends v1/logs, v1/traces and v1/metrics itself, so name the base url or set the endpoint of that one signal"
    )]
    SignalInBase { endpoint: String },

    #[error(transparent)]
    Headers(#[from] OtlpHeadersError),

    #[error(transparent)]
    Tls(#[from] TlsError),

    #[error(transparent)]
    Exporter(#[from] ExporterBuildError),
}

impl ExportError {
    pub const fn kind(&self) -> &'static str {
        match self {
            Self::SignalInBase { .. } => "signal_in_base_endpoint",
            Self::Headers(_) => "adapters::OtlpHeadersError",
            Self::Tls(_) => "frameworks::telemetry::TlsError",
            Self::Exporter(_) => "opentelemetry_otlp::ExporterBuildError",
        }
    }
}

type Closer = Box<dyn FnOnce(Duration) -> OTelSdkResult + Send>;

#[derive(Debug)]
pub struct TelemetryExport {
    logs: Option<SdkLoggerProvider>,
    traces: Option<SdkTracerProvider>,
    metrics: Option<SdkMeterProvider>,
    cutoff: Arc<Cutoff>,
    flush_timeout: Duration,
    metric_interval: Duration,
}

struct Route {
    exporter: OtlpExporterConfig,
    courier: Courier,
}

pub fn scope() -> InstrumentationScope {
    InstrumentationScope::builder(SCOPE)
        .with_version(env!("CARGO_PKG_VERSION"))
        .with_schema_url(SCHEMA_URL)
        .build()
}

impl TelemetryExport {
    pub fn start(
        cfg: &TelemetryConfig,
        headers: &OtlpHeaders,
    ) -> Result<Option<Self>, ExportError> {
        let otlp = &cfg.otlp;
        if otlp.is_off() {
            return Ok(None);
        }
        if otlp.base_names_a_signal() {
            return Err(ExportError::SignalInBase {
                endpoint: otlp.endpoint.clone(),
            });
        }
        let cutoff = Arc::new(Cutoff::default());
        let route = |signal| route_of(otlp, headers, signal, &cutoff);
        let resource = resource_of(&cfg.service_name);
        let logs = logger_provider(route(OtlpSignal::Logs)?, &resource)?;
        let traces = tracer_provider(route(OtlpSignal::Traces)?, &resource)?;
        let metrics = meter_provider(route(OtlpSignal::Metrics)?, &resource, otlp)?;
        Ok(Some(Self {
            logs,
            traces,
            metrics,
            cutoff,
            flush_timeout: Duration::from_millis(otlp.flush_timeout_ms),
            metric_interval: Duration::from_millis(otlp.metric_interval_ms),
        }))
    }

    pub const fn logs(&self) -> Option<&SdkLoggerProvider> {
        self.logs.as_ref()
    }

    pub const fn traces(&self) -> Option<&SdkTracerProvider> {
        self.traces.as_ref()
    }

    pub const fn metrics(&self) -> Option<&SdkMeterProvider> {
        self.metrics.as_ref()
    }

    pub fn survey_interval(&self) -> Option<Duration> {
        self.metrics.is_some().then_some(self.metric_interval)
    }

    fn closers(&mut self) -> Vec<(OtlpSignal, Closer)> {
        let mut closers: Vec<(OtlpSignal, Closer)> = Vec::new();
        if let Some(provider) = self.logs.take() {
            let close = move |budget| provider.shutdown_with_timeout(budget);
            closers.push((OtlpSignal::Logs, Box::new(close)));
        }
        if let Some(provider) = self.traces.take() {
            let close = move |budget| provider.shutdown_with_timeout(budget);
            closers.push((OtlpSignal::Traces, Box::new(close)));
        }
        if let Some(provider) = self.metrics.take() {
            let close = move |budget| provider.shutdown_with_timeout(budget);
            closers.push((OtlpSignal::Metrics, Box::new(close)));
        }
        closers
    }
}

impl Drop for TelemetryExport {
    fn drop(&mut self) {
        self.cutoff.set(Instant::now() + self.flush_timeout);
        for (signal, error) in close_all(self.closers(), self.flush_timeout) {
            log_unflushed(signal, &error);
        }
    }
}

fn close_all(
    closers: Vec<(OtlpSignal, Closer)>,
    budget: Duration,
) -> Vec<(OtlpSignal, OTelSdkError)> {
    let deadline = Instant::now() + budget;
    let (done, outcomes) = mpsc::channel();
    let mut pending: Vec<OtlpSignal> = Vec::new();
    for (signal, close) in closers {
        pending.push(signal);
        let done = done.clone();
        std::thread::spawn(move || {
            let _quiet = Context::enter_telemetry_suppressed_scope();
            done.send((signal, close(budget))).ok();
        });
    }
    let mut failures = Vec::new();
    while !pending.is_empty() {
        let left = deadline.saturating_duration_since(Instant::now());
        let Ok((signal, outcome)) = outcomes.recv_timeout(left) else {
            break;
        };
        pending.retain(|waiting| *waiting != signal);
        failures.extend(outcome.err().map(|error| (signal, error)));
    }
    failures.extend(
        pending
            .into_iter()
            .map(|signal| (signal, OTelSdkError::Timeout(budget))),
    );
    failures
}

fn log_unflushed(signal: OtlpSignal, error: &OTelSdkError) {
    let error_type = match error {
        OTelSdkError::Timeout(_) => "timeout",
        OTelSdkError::AlreadyShutdown | OTelSdkError::InternalFailure(_) => {
            "opentelemetry_sdk::error::OTelSdkError"
        }
    };
    tracing::warn!(
        name: "pm3.telemetry.flush_failed",
        {
            pm3.telemetry.signal = signal.as_str(),
            error.type = error_type,
            exception.message = %error,
        },
        "the last daemon telemetry did not reach the otlp collector, logs stay in pm3.log",
    );
}

fn resource_of(service_name: &str) -> Resource {
    Resource::builder()
        .with_service_name(service_name.to_string())
        .with_schema_url(
            [
                KeyValue::new("service.version", env!("CARGO_PKG_VERSION")),
                KeyValue::new("service.instance.id", Uuid::new_v4().to_string()),
            ],
            SCHEMA_URL,
        )
        .build()
}

fn route_of(
    otlp: &OtlpConfig,
    headers: &OtlpHeaders,
    signal: OtlpSignal,
    cutoff: &Arc<Cutoff>,
) -> Result<Option<Route>, TlsError> {
    let exporter = otlp.exporter(signal);
    if exporter.endpoint.is_empty() {
        return Ok(None);
    }
    let transport = Transport::new(
        tls_config(&exporter)?,
        headers.of(signal),
        exporter.max_response_bytes,
    );
    let courier = Courier::new(signal, &exporter, transport, Arc::clone(cutoff));
    Ok(Some(Route { exporter, courier }))
}

fn routed<B: WithExportConfig + WithHttpConfig>(builder: B, route: Route) -> B {
    let Route { exporter, courier } = route;
    let builder = builder
        .with_endpoint(exporter.endpoint)
        .with_protocol(Protocol::HttpBinary)
        .with_timeout(Duration::from_millis(exporter.timeout_ms))
        .with_http_client(courier)
        .with_retry_policy(RetryPolicy::disabled())
        .with_max_request_body_size(exporter.max_request_bytes);
    if exporter.compression == OTLP_COMPRESSION_GZIP {
        return builder.with_compression(Compression::Gzip);
    }
    builder
}

fn logger_provider(
    route: Option<Route>,
    resource: &Resource,
) -> Result<Option<SdkLoggerProvider>, ExporterBuildError> {
    let Some(route) = route else {
        return Ok(None);
    };
    let exporter = routed(LogExporter::builder().with_http(), route).build()?;
    Ok(Some(
        SdkLoggerProvider::builder()
            .with_resource(resource.clone())
            .with_log_processor(Stamp)
            .with_batch_exporter(exporter)
            .build(),
    ))
}

fn tracer_provider(
    route: Option<Route>,
    resource: &Resource,
) -> Result<Option<SdkTracerProvider>, ExporterBuildError> {
    let Some(route) = route else {
        return Ok(None);
    };
    let exporter = routed(SpanExporter::builder().with_http(), route).build()?;
    Ok(Some(
        SdkTracerProvider::builder()
            .with_resource(resource.clone())
            .with_batch_exporter(exporter)
            .build(),
    ))
}

fn meter_provider(
    route: Option<Route>,
    resource: &Resource,
    otlp: &OtlpConfig,
) -> Result<Option<SdkMeterProvider>, ExporterBuildError> {
    let Some(route) = route else {
        return Ok(None);
    };
    let exporter = routed(MetricExporter::builder().with_http(), route)
        .with_temporality(temporality_named(&otlp.temporality))
        .build()?;
    let reader = PeriodicReader::builder(exporter)
        .with_interval(Duration::from_millis(otlp.metric_interval_ms))
        .build();
    let builder = SdkMeterProvider::builder()
        .with_resource(resource.clone())
        .with_reader(reader);
    let builder = if otlp.histogram_aggregation == OTLP_HISTOGRAM_EXPONENTIAL {
        builder.with_view(exponential_histogram)
    } else {
        builder
    };
    Ok(Some(builder.build()))
}

#[cfg(test)]
#[path = "../tests/telemetry_export_tests.rs"]
mod tests;

pub mod app;
mod loader;
mod otlp;
mod schema;
mod validate;

pub const DEFAULT_CONFIG: &str = include_str!("../../../config.yaml");

pub use self::{
    app::{check_config, default_telemetry, load_and_parse_config, load_config_file, show_config},
    loader::{ConfigLoadError, load_config, substitute_env_vars},
    otlp::{
        OTLP_COMPRESSION_GZIP, OTLP_HISTOGRAM_EXPONENTIAL, OTLP_TEMPORALITY_DELTA,
        OTLP_TEMPORALITY_LOW_MEMORY, OtlpConfig, OtlpExporterConfig, OtlpOverrides, OtlpSignal,
    },
    schema::{
        AppConfig, ConfigError, LOG_FORMAT_PRETTY, NotifyConfig, NotifyMessages, Pm3Config,
        RESTART_CONDITION_ON_FAILURE, RestartConfig, STOP_SIGNAL_TERM, SandboxConfig,
        ServiceConfig, TelemetryConfig,
    },
    validate::validate_config,
};

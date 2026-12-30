use crate::AppConfig;

pub fn log_startup_banner(cfg: &AppConfig, socket_path: &str) {
    let home = cfg.pm3.home.as_str();
    let sandbox_mode = cfg.pm3.sandbox.mode.as_str();
    let sandbox_network = cfg.pm3.sandbox.network;
    let log_level = cfg.telemetry.log_level.as_str();
    let log_format = cfg.telemetry.log_format.as_str();
    tracing::info!(
        name: "pm3.daemon.started",
        target: "pm3::startup",
        {
            pm3.socket_path = socket_path,
            pm3.home = home,
            pm3.sandbox.mode = sandbox_mode,
            pm3.sandbox.network = sandbox_network,
            pm3.telemetry.log_level = log_level,
            pm3.telemetry.log_format = log_format,
        },
        "pm3 daemon is up",
    );
}

#[cfg(test)]
#[path = "tests/startup_tests.rs"]
mod tests;

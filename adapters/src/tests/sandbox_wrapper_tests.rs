use usecases::{ReadScope, SandboxMode};

use super::{super::backend::HostSandbox, *};
use crate::process_records::sandbox_policy;

const BWRAP_PROGRAM: &str = "bwrap";
const SEATBELT_PROGRAM: &str = "/usr/bin/sandbox-exec";
const MXC_PROGRAM: &str = "C:/pm3/pm3.exe";

const fn program_of(backend: SandboxBackend) -> &'static str {
    match backend {
        SandboxBackend::Seatbelt => SEATBELT_PROGRAM,
        SandboxBackend::Bwrap => BWRAP_PROGRAM,
        SandboxBackend::Mxc => MXC_PROGRAM,
    }
}

fn host(backend: SandboxBackend) -> HostSandbox {
    HostSandbox {
        backend,
        program: program_of(backend).to_string(),
    }
}

fn wrapper(host: Option<HostSandbox>) -> SandboxCommandWrapper {
    SandboxCommandWrapper::new(host, vec!["/usr".to_string()])
}

fn policy(mode: SandboxMode, writable_roots: &[&str]) -> SandboxPolicy {
    sandbox_policy(mode, ReadScope::Full, false, writable_roots)
}

#[test]
fn a_seatbelt_backend_wraps_with_sandbox_exec() {
    let sandbox = wrapper(Some(host(SandboxBackend::Seatbelt)));
    let wrapped = sandbox
        .wrap(
            "api",
            &policy(SandboxMode::WorkspaceWrite, &[]),
            "/usr/bin/node",
            &[],
        )
        .expect("seatbelt should wrap");
    assert_eq!(wrapped.program, SEATBELT_PROGRAM);
}

#[test]
fn a_bwrap_backend_wraps_with_bubblewrap() {
    let sandbox = wrapper(Some(host(SandboxBackend::Bwrap)));
    let wrapped = sandbox
        .wrap(
            "api",
            &policy(SandboxMode::WorkspaceWrite, &[]),
            "/usr/bin/node",
            &[],
        )
        .expect("bwrap should wrap");
    assert_eq!(wrapped.program, BWRAP_PROGRAM);
}

#[test]
fn a_bwrap_backend_lays_the_configured_read_allowlist_in() {
    let sandbox = wrapper(Some(host(SandboxBackend::Bwrap)));
    let confined = SandboxPolicy {
        read: ReadScope::Minimal,
        ..policy(SandboxMode::WorkspaceWrite, &[])
    };
    let wrapped = sandbox
        .wrap("api", &confined, "/usr/bin/node", &[])
        .expect("bwrap should wrap");
    assert!(
        wrapped.args.iter().any(|item| item == "/usr"),
        "got: {:?}",
        wrapped.args
    );
}

#[test]
fn a_missing_backend_refuses_to_start_a_confined_app() {
    let sandbox = wrapper(None);
    let err = sandbox
        .wrap(
            "api",
            &policy(SandboxMode::WorkspaceWrite, &[]),
            "/usr/bin/node",
            &[],
        )
        .unwrap_err();
    assert!(
        matches!(err, SandboxError::NoBackend { ref app } if app == "api"),
        "got: {err}"
    );
}

#[test]
fn a_missing_backend_also_refuses_a_read_only_app() {
    let sandbox = wrapper(None);
    let err = sandbox
        .wrap("api", &policy(SandboxMode::ReadOnly, &[]), "/bin/ls", &[])
        .unwrap_err();
    assert!(matches!(err, SandboxError::NoBackend { .. }), "got: {err}");
}

#[test]
fn an_unconfined_app_runs_unwrapped_even_without_a_backend() {
    let sandbox = wrapper(None);
    let wrapped = sandbox
        .wrap(
            "api",
            &policy(SandboxMode::DangerFullAccess, &[]),
            "/usr/bin/node",
            &["server.js".to_string()],
        )
        .expect("an unconfined app needs no backend");
    assert_eq!(wrapped.program, "/usr/bin/node");
    assert_eq!(wrapped.args, ["server.js".to_string()]);
}

#[test]
fn seatbelt_carries_an_awkward_writable_root_as_a_parameter_instead_of_escaping_it() {
    let sandbox = wrapper(Some(host(SandboxBackend::Seatbelt)));
    let wrapped = sandbox
        .wrap(
            "api",
            &policy(SandboxMode::WorkspaceWrite, &["/srv/a\"b\nc"]),
            "/usr/bin/node",
            &[],
        )
        .expect("a parameter needs no escaping");
    assert!(
        wrapped
            .args
            .iter()
            .any(|item| item == "WRITABLE_0=/srv/a\"b\nc"),
        "got: {:?}",
        wrapped.args
    );
}

#[test]
fn bwrap_accepts_a_writable_root_that_a_seatbelt_profile_cannot_render() {
    let sandbox = wrapper(Some(host(SandboxBackend::Bwrap)));
    let wrapped = sandbox
        .wrap(
            "api",
            &policy(SandboxMode::WorkspaceWrite, &["/srv/a\nb"]),
            "/usr/bin/node",
            &[],
        )
        .expect("bwrap passes roots as argv, so a newline is harmless");
    assert!(
        wrapped.args.iter().any(|item| item == "/srv/a\nb"),
        "got: {:?}",
        wrapped.args
    );
}

fn listening_policy() -> SandboxPolicy {
    SandboxPolicy {
        listen_ports: vec![8089],
        ..policy(SandboxMode::WorkspaceWrite, &[])
    }
}

#[test]
fn a_bwrap_backend_refuses_listen_ports() {
    let sandbox = wrapper(Some(host(SandboxBackend::Bwrap)));
    let err = sandbox
        .wrap("api", &listening_policy(), "/usr/bin/node", &[])
        .unwrap_err();
    assert!(
        matches!(err, SandboxError::ListenUnsupported { ref app } if app == "api"),
        "got: {err}"
    );
}

#[test]
fn a_seatbelt_backend_opens_the_listen_ports() {
    let sandbox = wrapper(Some(host(SandboxBackend::Seatbelt)));
    let wrapped = sandbox
        .wrap("api", &listening_policy(), "/usr/bin/node", &[])
        .expect("seatbelt opens a port");
    assert!(
        wrapped
            .args
            .iter()
            .any(|arg| arg.contains("localhost:8089")),
        "got: {:?}",
        wrapped.args
    );
}

#[test]
fn an_mxc_backend_refuses_a_program_that_is_not_there() {
    let sandbox = wrapper(Some(host(SandboxBackend::Mxc)));
    let missing = "/nonexistent/server.exe".to_string();
    let err = sandbox
        .wrap(
            "api",
            &policy(SandboxMode::WorkspaceWrite, &[]),
            &missing,
            &[],
        )
        .unwrap_err();
    assert!(
        matches!(err, SandboxError::ProgramUnavailable { ref app, ref program } if app == "api" && *program == missing),
        "got: {err}"
    );
}

#[test]
fn an_mxc_backend_reports_the_policy_it_cannot_enforce() {
    let sandbox = wrapper(Some(host(SandboxBackend::Mxc)));
    let program = std::env::current_exe().expect("the test binary");
    let err = sandbox
        .wrap(
            "api",
            &policy(SandboxMode::WorkspaceWrite, &[]),
            &program.to_string_lossy(),
            &[],
        )
        .unwrap_err();
    assert!(
        matches!(err, SandboxError::FullReadUnsupported { ref app } if app == "api"),
        "got: {err}"
    );
}

use usecases::{ReadScope, SandboxMode};

use super::*;
use crate::process_records::sandbox_policy;

const PM3: &str = "C:/pm3/pm3.exe";
const NODE: &str = "C:/node/node.exe";
const WORK: &str = "C:/srv/web";

fn policy() -> SandboxPolicy {
    sandbox_policy(
        SandboxMode::WorkspaceWrite,
        ReadScope::Minimal,
        false,
        &[WORK],
    )
}

fn wrap(policy: &SandboxPolicy, program: &str) -> Result<WrappedCommand, SandboxError> {
    mxc_argv(PM3, "web", policy, program, &["--port".to_string()])
}

fn granted(policy: &SandboxPolicy, program: &str) -> MxcPolicy {
    let wrapped = wrap(policy, program).expect("the policy is enforceable");
    serde_json::from_str(&wrapped.args[1]).expect("the policy travels as json")
}

fn refused_path(policy: &SandboxPolicy, program: &str) -> String {
    let error = wrap(policy, program).unwrap_err();
    let SandboxError::UnsupportedPath { app, path } = error else {
        panic!("got: {error}");
    };
    assert_eq!(app, "web");
    path
}

#[test]
fn the_service_runs_behind_the_sandbox_subcommand() {
    let wrapped = wrap(&policy(), NODE).expect("the policy is enforceable");
    assert_eq!(wrapped.program, PM3);
    assert_eq!(wrapped.args[0], "__sandbox");
    assert_eq!(wrapped.args[2..], ["--", r"C:\node\node.exe", "--port"]);
}

#[test]
fn every_grant_becomes_a_native_path() {
    let confined = SandboxPolicy {
        derived_roots: vec!["C:/tmp/".to_string()],
        readable_roots: vec!["D:/data".to_string()],
        derived_readable_roots: vec!["E:/".to_string()],
        unreadable_roots: vec!["C:/pm3/state".to_string()],
        ..policy()
    };
    assert_eq!(
        granted(&confined, NODE),
        MxcPolicy {
            readwrite: vec![r"C:\srv\web".to_string(), r"C:\tmp".to_string()],
            readonly: vec![
                r"D:\data".to_string(),
                r"E:\".to_string(),
                r"C:\node\node.exe".to_string(),
            ],
            denied: vec![r"C:\pm3\state".to_string()],
            network: false,
        }
    );
}

#[test]
fn a_read_grant_inside_a_writable_root_stays_writable() {
    let confined = SandboxPolicy {
        readable_roots: vec!["c:/SRV/web/assets".to_string()],
        ..policy()
    };
    let granted = granted(&confined, "C:/srv/web/server.exe");
    assert!(granted.readonly.is_empty(), "got: {:?}", granted.readonly);
}

#[test]
fn an_open_network_is_carried_over() {
    let confined = SandboxPolicy {
        network: true,
        ..policy()
    };
    assert!(granted(&confined, NODE).network);
}

#[test]
fn a_listen_port_is_refused() {
    let confined = SandboxPolicy {
        listen_ports: vec![8080],
        ..policy()
    };
    let error = wrap(&confined, NODE).unwrap_err();
    assert!(
        matches!(error, SandboxError::ListenUnsupported { ref app } if app == "web"),
        "got: {error}"
    );
}

#[test]
fn a_full_read_scope_is_refused() {
    let confined = SandboxPolicy {
        read: ReadScope::Full,
        ..policy()
    };
    let error = wrap(&confined, NODE).unwrap_err();
    assert!(
        matches!(error, SandboxError::FullReadUnsupported { ref app } if app == "web"),
        "got: {error}"
    );
}

#[test]
fn a_batch_file_is_refused_however_its_name_is_spelled() {
    for script in [
        "C:/srv/run.bat",
        "C:/srv/run.CMD",
        "C:/srv/run.bat.",
        "C:/srv/run.cmd ",
    ] {
        let error = wrap(&policy(), script).unwrap_err();
        assert!(
            matches!(error, SandboxError::BatchScript { ref program, .. } if program == script),
            "got: {error}"
        );
    }
}

#[test]
fn a_program_off_the_local_drives_is_refused() {
    for program in [
        "//nas/share/web.exe",
        "/srv/web.exe",
        "C:web.exe",
        "1:/web.exe",
        "C:/srv/web.exe:stream",
        "",
    ] {
        assert_eq!(refused_path(&policy(), program), program);
    }
}

#[test]
fn a_policy_path_off_the_local_drives_is_refused() {
    let share = "//nas/share".to_string();
    let cases = [
        SandboxPolicy {
            writable_roots: vec![share.clone()],
            ..policy()
        },
        SandboxPolicy {
            readable_roots: vec![share.clone()],
            ..policy()
        },
        SandboxPolicy {
            unreadable_roots: vec![share.clone()],
            ..policy()
        },
    ];
    for confined in cases {
        assert_eq!(refused_path(&confined, NODE), share);
    }
}

#[test]
fn a_root_encloses_paths_regardless_of_case() {
    assert!(encloses(r"C:\Srv", r"c:\srv\web"));
    assert!(!encloses(r"C:\srv", r"C:\srvother"));
}

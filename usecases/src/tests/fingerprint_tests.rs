use entities::{ReadScope, ReadyProbe, SandboxMode, SandboxPolicy};

use super::*;

fn spec() -> AppSpec {
    AppSpec {
        env_origin: entities::EnvOrigin::default(),
        max_memory_kib: None,
        ready_probe: None,
        liveness_probe: None,
        listen_timeout_ms: None,
        stop_exit_codes: Vec::new(),
        self_responsible: false,
        priority: crate::Priority::Background,
        name: "api".to_string(),
        script: "/usr/bin/node".to_string(),
        args: vec!["server.js".to_string(), "--port=8080".to_string()],
        cwd: "/srv/api".to_string(),
        env: vec![
            EnvValue::new("PORT", "8080", EnvScope::App),
            EnvValue::new("HOME", "/srv/api", EnvScope::App),
        ],
        autorestart: true,
        min_uptime_ms: 1000,
        max_restarts: 15,
        restart_delay_ms: 0,
        max_restart_delay_ms: 15000,
        schedule: None,
        depends_on: Vec::new(),
        sandbox: SandboxPolicy {
            writable_roots: vec!["/srv/api/state".to_string()],
            derived_roots: vec!["/srv/pm3/logs".to_string()],
            ..crate::ports_test_helpers::spec("api").sandbox
        },
    }
}

fn with_sandbox(policy: SandboxPolicy) -> AppSpec {
    AppSpec {
        sandbox: policy,
        ..spec()
    }
}

#[test]
fn the_same_spec_always_renders_the_same_text() {
    assert_eq!(render_identity(&spec()), render_identity(&spec()));
}

#[test]
fn the_environment_renders_in_key_order_however_it_was_declared() {
    let reordered = AppSpec {
        env: spec().env.into_iter().rev().collect(),
        ..spec()
    };
    assert_eq!(render_identity(&spec()), render_identity(&reordered));
}

#[test]
fn duplicate_environment_keys_render_in_value_order() {
    let one = AppSpec {
        env: vec![
            EnvValue::new("PORT", "8080", EnvScope::App),
            EnvValue::new("PORT", "9090", EnvScope::App),
        ],
        ..spec()
    };
    let other = AppSpec {
        env: one.env.iter().cloned().rev().collect(),
        ..spec()
    };
    assert_eq!(render_identity(&one), render_identity(&other));
}

#[test]
fn roots_pm3_derived_from_its_own_environment_leave_the_identity_unchanged() {
    let elsewhere = with_sandbox(SandboxPolicy {
        derived_roots: vec![
            "/private/var/folders/xy/T".to_string(),
            "/srv/pm3/logs".to_string(),
        ],
        ..spec().sandbox
    });
    assert_eq!(render_identity(&spec()), render_identity(&elsewhere));
}

#[test]
fn a_daemon_without_a_temporary_directory_reads_the_same_identity() {
    let bare = with_sandbox(SandboxPolicy {
        derived_roots: Vec::new(),
        ..spec().sandbox
    });
    assert_eq!(render_identity(&spec()), render_identity(&bare));
}

#[test]
fn the_restart_policy_leaves_the_identity_unchanged() {
    let retuned = AppSpec {
        autorestart: false,
        min_uptime_ms: 5000,
        max_restarts: 1,
        restart_delay_ms: 250,
        max_restart_delay_ms: 15000,
        ..spec()
    };
    assert_eq!(render_identity(&spec()), render_identity(&retuned));
}

#[test]
fn a_different_program_renders_differently() {
    let upgraded = AppSpec {
        script: "/opt/node/bin/node".to_string(),
        ..spec()
    };
    assert_ne!(render_identity(&spec()), render_identity(&upgraded));
}

#[test]
fn reordering_the_arguments_renders_differently() {
    let swapped = AppSpec {
        args: spec().args.into_iter().rev().collect(),
        ..spec()
    };
    assert_ne!(render_identity(&spec()), render_identity(&swapped));
}

#[test]
fn a_different_working_directory_renders_differently() {
    let moved = AppSpec {
        cwd: "/srv/other".to_string(),
        ..spec()
    };
    assert_ne!(render_identity(&spec()), render_identity(&moved));
}

#[test]
fn a_different_environment_value_renders_differently() {
    let retuned = AppSpec {
        env: vec![EnvValue::new("PORT", "9090", EnvScope::App)],
        ..spec()
    };
    assert_ne!(render_identity(&spec()), render_identity(&retuned));
}

#[test]
fn a_renamed_service_renders_differently() {
    let renamed = AppSpec {
        name: "web".to_string(),
        ..spec()
    };
    assert_ne!(render_identity(&spec()), render_identity(&renamed));
}

#[test]
fn a_declared_writable_root_renders_differently() {
    let widened = with_sandbox(SandboxPolicy {
        writable_roots: vec!["/srv".to_string()],
        ..spec().sandbox
    });
    assert_ne!(render_identity(&spec()), render_identity(&widened));
}

#[test]
fn a_different_sandbox_mode_renders_differently() {
    let opened = with_sandbox(SandboxPolicy {
        mode: SandboxMode::DangerFullAccess,
        ..spec().sandbox
    });
    assert_ne!(render_identity(&spec()), render_identity(&opened));
}

#[test]
fn granting_the_network_renders_differently() {
    let online = with_sandbox(SandboxPolicy {
        network: true,
        ..spec().sandbox
    });
    assert_ne!(render_identity(&spec()), render_identity(&online));
}

#[test]
fn an_argument_holding_a_newline_cannot_forge_another_field() {
    let smuggled = AppSpec {
        args: vec!["a\ncwd 10 /srv/other".to_string()],
        ..spec()
    };
    let honest = AppSpec {
        args: vec!["a".to_string()],
        cwd: "/srv/other".to_string(),
        ..spec()
    };
    assert_ne!(render_identity(&smuggled), render_identity(&honest));
}

#[test]
fn every_field_is_length_prefixed() {
    let rendered = render_identity(&spec());
    assert!(
        rendered.contains("program 13 /usr/bin/node\n"),
        "got: {rendered}"
    );
}

#[test]
fn a_pid_answering_its_recorded_token_is_confirmed() {
    let observed = Liveness::Alive("Mon Jan  1 00:00:00".to_string());
    assert!(identity_confirmed(&observed, Some("Mon Jan  1 00:00:00")));
}

#[test]
fn a_pid_answering_another_token_is_not_confirmed() {
    let observed = Liveness::Alive("Tue Jan  2 00:00:00".to_string());
    assert!(!identity_confirmed(&observed, Some("Mon Jan  1 00:00:00")));
}

#[test]
fn a_pid_with_no_token_on_record_is_never_confirmed() {
    let observed = Liveness::Alive("Mon Jan  1 00:00:00".to_string());
    assert!(!identity_confirmed(&observed, None));
}

#[test]
fn a_pid_that_cannot_be_read_is_never_confirmed() {
    assert!(!identity_confirmed(&Liveness::Unreadable, Some("token")));
}

#[test]
fn a_pid_the_kernel_handed_on_no_longer_matches_its_token() {
    let observed = Liveness::Alive("Tue Jan  2 00:00:00".to_string());
    assert!(pid_was_recycled(&observed, Some("Mon Jan  1 00:00:00")));
}

#[test]
fn a_pid_that_still_answers_its_own_token_was_not_recycled() {
    let observed = Liveness::Alive("Mon Jan  1 00:00:00".to_string());
    assert!(!pid_was_recycled(&observed, Some("Mon Jan  1 00:00:00")));
}

#[test]
fn a_pid_with_no_token_on_record_is_never_judged_recycled() {
    let observed = Liveness::Alive("Mon Jan  1 00:00:00".to_string());
    assert!(!pid_was_recycled(&observed, None));
}

#[test]
fn a_pid_that_cannot_be_read_is_never_judged_recycled() {
    assert!(!pid_was_recycled(&Liveness::Unreadable, Some("token")));
}

#[test]
fn a_pid_that_is_gone_is_never_judged_recycled() {
    assert!(!pid_was_recycled(&Liveness::Gone, Some("token")));
}

#[test]
fn a_different_read_scope_renders_differently() {
    let confined = with_sandbox(SandboxPolicy {
        read: ReadScope::Full,
        ..spec().sandbox
    });
    assert_ne!(render_identity(&spec()), render_identity(&confined));
}

#[test]
fn a_declared_readable_root_renders_differently() {
    let widened = with_sandbox(SandboxPolicy {
        readable_roots: vec!["/usr/local/share".to_string()],
        ..spec().sandbox
    });
    assert_ne!(render_identity(&spec()), render_identity(&widened));
}

#[test]
fn a_readable_root_cannot_pose_as_a_writable_root() {
    let readable = with_sandbox(SandboxPolicy {
        writable_roots: Vec::new(),
        readable_roots: vec!["/srv/api/state".to_string()],
        ..spec().sandbox
    });
    assert_ne!(render_identity(&spec()), render_identity(&readable));
}

#[test]
fn the_ready_probe_leaves_the_identity_unchanged() {
    let reprobed = AppSpec {
        ready_probe: Some(ReadyProbe::Tcp {
            host: "127.0.0.1".to_string(),
            port: 8080,
        }),
        listen_timeout_ms: Some(5000),
        ..spec()
    };
    assert_eq!(render_identity(&spec()), render_identity(&reprobed));
}

#[test]
fn the_scope_of_a_value_stays_out_of_the_identity() {
    let declared = render_identity(&AppSpec {
        env: vec![EnvValue::new("PORT", "8080", EnvScope::App)],
        ..spec()
    });
    let injected = render_identity(&AppSpec {
        env: vec![EnvValue::injected("PORT", "8080")],
        ..spec()
    });
    assert_eq!(
        declared, injected,
        "where a value came from is deployment context, not process identity"
    );
}

#[test]
fn the_home_pm3_injects_stays_part_of_the_identity() {
    let with_home = render_identity(&AppSpec {
        env: vec![EnvValue::injected("HOME", "/home/dev")],
        ..spec()
    });
    let without = render_identity(&AppSpec {
        env: Vec::new(),
        ..spec()
    });
    assert_ne!(
        with_home, without,
        "a service launched with a different home is a different process"
    );
}

#[test]
fn a_global_value_never_reaches_the_identity_at_all() {
    let with_global = render_identity(&AppSpec {
        env: vec![EnvValue::new("TZ", "UTC", EnvScope::Global)],
        ..spec()
    });
    let without = render_identity(&AppSpec {
        env: Vec::new(),
        ..spec()
    });
    assert_eq!(with_global, without, "got: {with_global}");
}

#[test]
fn an_app_value_that_shadows_a_global_one_still_counts() {
    let shadowed = render_identity(&AppSpec {
        env: vec![EnvValue::new("TZ", "UTC", EnvScope::App)],
        ..spec()
    });
    let inherited = render_identity(&AppSpec {
        env: vec![EnvValue::new("TZ", "UTC", EnvScope::Global)],
        ..spec()
    });
    assert_ne!(
        shadowed, inherited,
        "declaring a value pins it to the process, inheriting it does not"
    );
}

#[test]
fn self_responsibility_leaves_the_identity_unchanged() {
    let disclaimed = AppSpec {
        self_responsible: true,
        ..spec()
    };
    assert_eq!(render_identity(&spec()), render_identity(&disclaimed));
}

#[test]
fn priority_leaves_the_identity_unchanged() {
    let interactive = AppSpec {
        priority: crate::Priority::Interactive,
        ..spec()
    };
    assert_eq!(render_identity(&spec()), render_identity(&interactive));
}

#[test]
fn the_network_field_keeps_its_recorded_spelling() {
    let online = with_sandbox(SandboxPolicy {
        network: true,
        ..spec().sandbox
    });
    assert!(
        render_identity(&spec()).contains("network 6 denied\n"),
        "got: {}",
        render_identity(&spec())
    );
    assert!(
        render_identity(&online).contains("network 7 allowed\n"),
        "got: {}",
        render_identity(&online)
    );
}

#[test]
fn an_app_without_listen_ports_renders_no_listen_field() {
    assert!(
        !render_identity(&spec()).contains("listen"),
        "got: {}",
        render_identity(&spec())
    );
}

#[test]
fn a_listen_port_renders_after_the_recorded_fields() {
    let listening = with_sandbox(SandboxPolicy {
        listen_ports: vec![8089],
        ..spec().sandbox
    });
    let rendered = render_identity(&listening);
    assert!(rendered.contains("listen 4 8089\n"), "got: {rendered}");
    assert_eq!(
        rendered.replace("listen 4 8089\n", ""),
        render_identity(&spec())
    );
}

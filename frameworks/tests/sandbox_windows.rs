#![cfg(windows)]
#![allow(
    clippy::tests_outside_test_module,
    reason = "integration tests in tests/ are inherently outside #[cfg(test)]"
)]

mod common;

use std::{
    io::{Read as _, Write as _},
    net::{Ipv4Addr, TcpListener, TcpStream},
    path::{Path, PathBuf},
    time::Duration,
};

use self::common::{
    Home, MINIMAL_READ, PM3, PROBE_INTERVAL, READY_BUDGET, app_log, daemon_log, described_pid,
    home_with_read_scope, pm3, process_is_alive, service_dir, shell_invocation, shutdown_daemon,
    start_ok, stderr_of, wait_for_file, wait_for_log, wait_until_gone, workspace_of, write_apps,
};

const DONE: &str = "done";
const SETTLE: Duration = Duration::from_secs(5);
const POWERSHELL: &str = r"C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe";
const CURL: &str = r"C:\Windows\System32\curl.exe";
const GREETING: &str = "served";

fn confined_home(network: bool) -> Home {
    home_with_read_scope("workspace-write", network, MINIMAL_READ)
}

fn confined_app(home: &Home, name: &str, invocation: &str) -> PathBuf {
    let cwd = workspace_of(home);
    write_apps(
        home,
        &format!("apps:\n  - name: {name}\n    cwd: '{cwd}'\n    autorestart: false\n{invocation}"),
    )
}

fn start_confined(home: &Home, name: &str, command: &str) {
    start_ok(home, &confined_app(home, name, &shell_invocation(command)));
}

fn powershell_invocation(script: &str) -> String {
    format!(
        "    script: '{POWERSHELL}'\n    args:\n      - \"-NoProfile\"\n      - \"-Command\"\n      - '{script}'\n"
    )
}

fn run_probe(home: &Home, name: &str, command: &str) -> String {
    start_confined(home, name, &format!("({command}) 2>&1& echo {DONE}"));
    wait_for_log(&app_log(home, name), DONE)
}

fn free_port() -> u16 {
    TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
        .and_then(|probe| probe.local_addr())
        .expect("a free port")
        .port()
}

fn greeting_on(port: u16) -> Option<String> {
    let mut stream = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).ok()?;
    let mut heard = String::new();
    stream.read_to_string(&mut heard).ok()?;
    Some(heard)
}

fn dial_out(network: bool) -> String {
    let home = confined_home(network);
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).expect("a host listener");
    let port = listener.local_addr().expect("the listening address").port();
    std::thread::spawn(move || {
        while let Ok((mut stream, _peer)) = listener.accept() {
            write!(
                stream,
                "HTTP/1.0 200 OK\r\nContent-Length: {}\r\n\r\n{GREETING}",
                GREETING.len()
            )
            .ok();
        }
    });
    let command = format!("{CURL} -sS --max-time 3 http://127.0.0.1:{port}/");
    let seen = run_probe(&home, "dialer", &command);
    shutdown_daemon(&home);
    seen
}

fn size_of(path: &Path) -> u64 {
    std::fs::metadata(path).expect("the heartbeat file").len()
}

#[test]
#[ignore = "needs a Windows 11 host at build 26100.9550 / 26200.9550 or later"]
fn a_confined_app_writes_inside_its_directory_and_its_private_temp() {
    let home = confined_home(false);
    run_probe(
        &home,
        "writer",
        r"echo in> inside.txt& echo temp> %TEMP%\scratch.txt",
    );
    let work = home.root.join("work");
    assert!(work.join("inside.txt").is_file());
    assert!(work.join(".tmp").join("scratch.txt").is_file());
    shutdown_daemon(&home);
}

#[test]
#[ignore = "needs a Windows 11 host at build 26100.9550 / 26200.9550 or later"]
fn a_confined_app_cannot_write_outside_its_directory() {
    let home = confined_home(false);
    let outside = home.dir.path().join("escaped.txt");
    run_probe(
        &home,
        "escaper",
        &format!("echo escaped> {}", outside.display()),
    );
    assert!(!outside.exists(), "the sandbox must deny the write");
    shutdown_daemon(&home);
}

#[test]
#[ignore = "needs a Windows 11 host at build 26100.9550 / 26200.9550 or later"]
fn a_confined_app_cannot_read_the_credentials_of_another_service() {
    let home = confined_home(false);
    std::fs::create_dir_all(service_dir(&home)).expect("prepare the service directory");
    let secret = service_dir(&home).join("other.env");
    std::fs::write(&secret, "TOKEN=super-secret\n").expect("write the neighbour credentials");
    let seen = run_probe(&home, "peeper", &format!("type {}", secret.display()));
    assert!(!seen.contains("super-secret"), "got: {seen}");
    shutdown_daemon(&home);
}

#[test]
#[ignore = "needs a Windows 11 host at build 26100.9550 / 26200.9550 or later"]
fn a_closed_network_blocks_what_an_open_one_lets_out() {
    let open = dial_out(true);
    assert!(open.contains(GREETING), "got: {open}");
    let closed = dial_out(false);
    assert!(!closed.contains(GREETING), "got: {closed}");
}

#[test]
#[ignore = "needs a Windows 11 host at build 26100.9550 / 26200.9550 or later"]
fn a_service_with_the_network_open_answers_the_host() {
    let home = confined_home(true);
    let port = free_port();
    let script = format!(
        "$l=[Net.Sockets.TcpListener]::new([Net.IPAddress]::Loopback,{port}); $l.Start(); while($true){{ $c=$l.AcceptTcpClient(); $b=[Text.Encoding]::ASCII.GetBytes(''{GREETING}''); $c.GetStream().Write($b,0,$b.Length); $c.Close() }}"
    );
    start_ok(
        &home,
        &confined_app(&home, "server", &powershell_invocation(&script)),
    );
    let deadline = std::time::Instant::now() + READY_BUDGET;
    let mut heard = None;
    while heard.is_none() && std::time::Instant::now() < deadline {
        heard = greeting_on(port);
        std::thread::sleep(PROBE_INTERVAL);
    }
    assert_eq!(heard.as_deref(), Some(GREETING));
    shutdown_daemon(&home);
}

#[test]
#[ignore = "needs a Windows 11 host at build 26100.9550 / 26200.9550 or later"]
fn a_confined_app_hands_its_exit_code_through_the_sandbox() {
    let home = confined_home(false);
    start_confined(&home, "quitter", "exit 300");
    let seen = wait_for_log(&daemon_log(&home), "\"event_name\":\"pm3.app.exited\"");
    assert!(seen.contains("\"process.exit.code\":300"), "got: {seen}");
    shutdown_daemon(&home);
}

#[test]
#[ignore = "needs a Windows 11 host at build 26100.9550 / 26200.9550 or later"]
fn a_stopped_app_leaves_nothing_running_inside_the_sandbox() {
    let home = confined_home(false);
    let beat = home.root.join("work").join("beat.txt");
    let invocation = powershell_invocation(
        "while($true){ Add-Content beat.txt beat; Start-Sleep -Milliseconds 500 }",
    );
    start_ok(&home, &confined_app(&home, "beater", &invocation));
    wait_for_file(&beat);
    let pid = described_pid(&home, "beater");
    let stopped = pm3(&home, &["stop", "beater"]);
    assert!(stopped.status.success(), "{}", stderr_of(&stopped));
    assert!(!process_is_alive(pid), "the launcher should be gone");
    let settled = size_of(&beat);
    std::thread::sleep(SETTLE);
    assert_eq!(
        size_of(&beat),
        settled,
        "the service inside should be gone too"
    );
    shutdown_daemon(&home);
}

#[test]
#[ignore = "needs a Windows 11 host at build 26100.9550 / 26200.9550 or later"]
fn a_confined_app_outlives_its_daemon_and_is_reclaimed_by_the_next() {
    let home = confined_home(false);
    let invocation =
        format!("    script: '{PM3}'\n    args:\n      - \"__sleep\"\n      - \"60000\"\n");
    start_ok(&home, &confined_app(&home, "keeper", &invocation));
    let pid = described_pid(&home, "keeper");
    let left = pm3(&home, &["shutdown"]);
    assert!(left.status.success(), "{}", stderr_of(&left));
    wait_until_gone(&home.root.join("pm3.pid"));
    assert!(process_is_alive(pid), "the service should outlive pm3");
    let listed = pm3(&home, &["list"]);
    assert!(listed.status.success(), "{}", stderr_of(&listed));
    assert_eq!(described_pid(&home, "keeper"), pid);
    shutdown_daemon(&home);
}

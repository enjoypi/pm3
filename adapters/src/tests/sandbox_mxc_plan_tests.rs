use super::*;

const WORK: &str = r"C:\srv\web";

fn policy(readwrite: &[&str], readonly: &[&str]) -> MxcPolicy {
    let owned = |paths: &[&str]| paths.iter().map(|path| (*path).to_string()).collect();
    MxcPolicy {
        readwrite: owned(readwrite),
        readonly: owned(readonly),
        denied: vec![r"C:\pm3\state".to_string()],
        network: false,
    }
}

fn environment(name: &str) -> Vec<(String, String)> {
    vec![(name.to_string(), "value".to_string())]
}

fn line(args: &[&str]) -> String {
    let owned: Vec<String> = args.iter().map(|arg| (*arg).to_string()).collect();
    command_line(r"C:\My Apps\web.exe", &owned)
}

#[test]
fn a_policy_survives_the_trip_through_the_command_line() {
    let sent = policy(&[WORK], &[r"D:\data"]);
    let raw = serde_json::json!(sent).to_string();
    assert_eq!(decode_policy(&raw).expect("the policy decodes"), sent);
}

#[test]
fn a_garbled_policy_is_refused() {
    assert!(decode_policy("{}").is_err());
}

#[test]
fn a_missing_readable_path_is_left_out_while_denials_stay() {
    let planned = for_directory(policy(&[WORK], &[r"D:\data", r"D:\gone"]), WORK, &|path| {
        path == r"D:\data"
    });
    assert_eq!(planned.readonly, [r"D:\data"]);
    assert_eq!(planned.denied, [r"C:\pm3\state"]);
}

#[test]
fn a_working_directory_nobody_may_write_becomes_readable() {
    let planned = for_directory(policy(&[], &[]), WORK, &|_path| true);
    assert_eq!(planned.readonly, [WORK]);
}

#[test]
fn a_service_without_a_temp_variable_gets_one_inside_its_directory() {
    let temp = private_temp(&policy(&[WORK], &[]), WORK, &environment("HOME"));
    assert_eq!(temp.as_deref(), Some(r"C:\srv\web\.tmp"));
}

#[test]
fn a_declared_temp_variable_is_kept() {
    for name in ["TEMP", "tmp"] {
        let temp = private_temp(&policy(&[WORK], &[]), WORK, &environment(name));
        assert_eq!(temp, None);
    }
}

#[test]
fn a_read_only_service_gets_no_temp_directory() {
    assert_eq!(private_temp(&policy(&[], &[]), WORK, &[]), None);
}

#[test]
fn the_temp_directory_is_announced_under_both_names() {
    let announced = with_temp(environment("HOME"), Some(r"C:\srv\web\.tmp"));
    let names: Vec<&str> = announced
        .iter()
        .map(|(name, _value)| name.as_str())
        .collect();
    assert_eq!(names, ["HOME", "TEMP", "TMP"]);
    assert_eq!(announced[1].1, r"C:\srv\web\.tmp");
}

#[test]
fn an_environment_without_a_temp_directory_is_left_alone() {
    assert_eq!(with_temp(environment("HOME"), None), environment("HOME"));
}

#[test]
fn a_plain_argument_is_not_quoted() {
    assert_eq!(line(&["/C", r"a\b\"]), r#""C:\My Apps\web.exe" /C a\b\"#);
}

#[test]
fn awkward_arguments_are_quoted_the_way_windows_parses_them() {
    let cases = [
        ("", r#""""#),
        ("a b", r#""a b""#),
        ("a\tb", "\"a\tb\""),
        (r#"say "hi""#, r#""say \"hi\"""#),
        (r#"a"b"#, r#"a\"b"#),
        (r#"a\"b"#, r#"a\\\"b"#),
        (r"C:\a b\", r#""C:\a b\\""#),
    ];
    for (arg, expected) in cases {
        assert_eq!(line(&[arg]), format!(r#""C:\My Apps\web.exe" {expected}"#));
    }
}

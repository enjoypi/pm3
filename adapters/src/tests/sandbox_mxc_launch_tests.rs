use super::*;

#[test]
fn a_policy_that_is_not_json_never_reaches_the_sandbox() {
    let error = run_confined("not json", r"C:\srv\web.exe", &[])
        .unwrap_err()
        .to_string();
    assert!(
        error.starts_with("cannot read the sandbox policy"),
        "got: {error}"
    );
}

#[test]
fn a_closed_network_denies_every_direction() {
    let policy = network_policy(false);
    let egress = policy.egress.expect("an outbound policy");
    let ingress = policy.ingress.expect("an inbound policy");
    assert_eq!(egress.default, Some(NetworkAction::Deny));
    assert_eq!(ingress.default, Some(NetworkAction::Deny));
    assert_eq!(ingress.host_loopback, Some(NetworkAction::Deny));
}

#[test]
fn an_open_network_allows_every_direction() {
    let policy = network_policy(true);
    let egress = policy.egress.expect("an outbound policy");
    let ingress = policy.ingress.expect("an inbound policy");
    assert_eq!(egress.default, Some(NetworkAction::Allow));
    assert_eq!(ingress.default, Some(NetworkAction::Allow));
    assert_eq!(ingress.host_loopback, Some(NetworkAction::Allow));
}

use super::*;
use crate::ports_test_helpers::{spec, supervisor};

fn table_of(names: &[&str]) -> ProcessTable {
    let mut table = ProcessTable::new();
    for name in names {
        table.upsert(spec(name), 0);
    }
    table
}

fn named(name: &str) -> AppSelector {
    AppSelector::Name(name.to_string())
}

#[test]
fn a_start_is_keyed_and_resolved_by_the_services_it_names() {
    let table = table_of(&[]);
    let request = SupervisionRequest::Start {
        services: vec!["web".to_string()],
    };
    assert_eq!(request_keys(&table, &request), vec!["web"]);
    assert_eq!(names_to_resolve(&table, &request), vec!["web"]);
}

#[test]
fn a_listing_touches_no_service() {
    let table = table_of(&["web"]);
    assert_eq!(
        request_keys(&table, &SupervisionRequest::List),
        Vec::<String>::new()
    );
    assert_eq!(
        names_to_resolve(&table, &SupervisionRequest::List),
        Vec::<String>::new()
    );
}

#[test]
fn stopping_everything_touches_every_service_without_resolving() {
    let table = table_of(&["web", "db"]);
    assert_eq!(
        request_keys(&table, &SupervisionRequest::StopAll),
        vec!["web", "db"]
    );
    assert_eq!(
        names_to_resolve(&table, &SupervisionRequest::StopAll),
        Vec::<String>::new()
    );
}

#[test]
fn a_selector_by_id_names_the_service_holding_it() {
    let table = table_of(&["web", "db"]);
    let request = SupervisionRequest::Restart(AppSelector::Id(2));
    assert_eq!(request_keys(&table, &request), vec!["db"]);
    assert_eq!(names_to_resolve(&table, &request), vec!["db"]);
}

#[test]
fn an_unknown_id_names_nothing() {
    let table = table_of(&["web"]);
    let request = SupervisionRequest::Stop(AppSelector::Id(9));
    assert_eq!(request_keys(&table, &request), Vec::<String>::new());
}

#[test]
fn restarting_everything_resolves_every_service() {
    let table = table_of(&["web", "db"]);
    let request = SupervisionRequest::Restart(AppSelector::All);
    assert_eq!(names_to_resolve(&table, &request), vec!["web", "db"]);
}

#[test]
fn every_selector_request_is_keyed_by_its_service() {
    let table = table_of(&["web"]);
    for request in [
        SupervisionRequest::Describe(named("web")),
        SupervisionRequest::Stop(named("web")),
        SupervisionRequest::Delete(named("web")),
        SupervisionRequest::Reset(named("web")),
        SupervisionRequest::Signal {
            selector: named("web"),
            signal: "HUP".to_string(),
        },
    ] {
        assert_eq!(request_keys(&table, &request), vec!["web"]);
        assert_eq!(names_to_resolve(&table, &request), Vec::<String>::new());
    }
}

#[test]
fn the_supervisor_routes_requests_through_its_own_table() {
    let supervisor = supervisor();
    let request = SupervisionRequest::Restart(named("web"));
    assert_eq!(supervisor.request_keys(&request), vec!["web"]);
    assert_eq!(supervisor.names_to_resolve(&request), vec!["web"]);
}

#[tokio::test]
async fn a_resolved_declaration_is_handed_back() {
    let resolved = ResolvedSpecs::new(vec![("web".to_string(), Ok(spec("web")))]);
    let prepared = resolved.prepare("web").await.expect("web was resolved");
    assert_eq!(prepared.name, "web");
}

#[tokio::test]
async fn a_declaration_never_resolved_reads_as_missing() {
    let resolved = ResolvedSpecs::default();
    let err = resolved.prepare("web").await.unwrap_err();
    assert!(
        matches!(err, SpecResolveError::Missing { ref name, .. } if name == "web"),
        "got: {err}"
    );
}

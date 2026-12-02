use std::collections::HashMap;

use entities::AppSpec;

use crate::{
    ports::{SpecResolveError, SpecResolver},
    selector::AppSelector,
    supervision::SupervisionRequest,
    supervisor::Supervisor,
    table::ProcessTable,
};

const UNRESOLVED_REASON: &str = "pm3 did not resolve this declaration before handling the request";

#[must_use]
pub fn request_keys(table: &ProcessTable, request: &SupervisionRequest) -> Vec<String> {
    match request {
        SupervisionRequest::Start { services } => services.clone(),
        SupervisionRequest::List => Vec::new(),
        SupervisionRequest::StopAll => table.names_in_table_order(),
        SupervisionRequest::Describe(selector)
        | SupervisionRequest::Stop(selector)
        | SupervisionRequest::Restart(selector)
        | SupervisionRequest::Delete(selector)
        | SupervisionRequest::Reset(selector)
        | SupervisionRequest::Signal { selector, .. } => selected_names(table, selector),
    }
}

#[must_use]
pub fn names_to_resolve(table: &ProcessTable, request: &SupervisionRequest) -> Vec<String> {
    match request {
        SupervisionRequest::Start { services } => services.clone(),
        SupervisionRequest::Restart(selector) => selected_names(table, selector),
        SupervisionRequest::List
        | SupervisionRequest::StopAll
        | SupervisionRequest::Describe(_)
        | SupervisionRequest::Stop(_)
        | SupervisionRequest::Delete(_)
        | SupervisionRequest::Reset(_)
        | SupervisionRequest::Signal { .. } => Vec::new(),
    }
}

fn selected_names(table: &ProcessTable, selector: &AppSelector) -> Vec<String> {
    match selector {
        AppSelector::All => table.names_in_table_order(),
        AppSelector::Name(name) => vec![name.clone()],
        AppSelector::Id(_) => table
            .find(selector)
            .map(|record| record.runtime.name.clone())
            .into_iter()
            .collect(),
    }
}

#[derive(Debug, Default)]
pub struct ResolvedSpecs {
    specs: HashMap<String, Result<AppSpec, SpecResolveError>>,
}

impl ResolvedSpecs {
    #[must_use]
    pub fn new(resolved: Vec<(String, Result<AppSpec, SpecResolveError>)>) -> Self {
        Self {
            specs: resolved.into_iter().collect(),
        }
    }

    fn lookup(&self, name: &str) -> Result<AppSpec, SpecResolveError> {
        self.specs.get(name).cloned().unwrap_or_else(|| {
            Err(SpecResolveError::Missing {
                name: name.to_string(),
                reason: UNRESOLVED_REASON.to_string(),
            })
        })
    }
}

impl SpecResolver for ResolvedSpecs {
    fn prepare(
        &self,
        name: &str,
    ) -> impl Future<Output = Result<AppSpec, SpecResolveError>> + Send {
        std::future::ready(self.lookup(name))
    }
}

#[expect(
    clippy::multiple_inherent_impl,
    reason = "the request routing helpers live beside the resolution rules they read"
)]
impl Supervisor {
    #[must_use]
    pub fn request_keys(&self, request: &SupervisionRequest) -> Vec<String> {
        request_keys(&self.table, request)
    }

    #[must_use]
    pub fn names_to_resolve(&self, request: &SupervisionRequest) -> Vec<String> {
        names_to_resolve(&self.table, request)
    }
}

#[cfg(test)]
#[path = "tests/resolution_tests.rs"]
mod tests;

use std::sync::Arc;

use adapters::{DaemonCommand, ResolvedSpecs, SpecResolver as _, SpecSource, fail_span};
use tokio::sync::{Semaphore, mpsc};
use tracing::Instrument as _;

use super::{actor::Daemon, events::DaemonEvent, spans::command_span};

#[expect(
    clippy::multiple_inherent_impl,
    reason = "command admission lives in its own file to keep actor.rs focused on event dispatch"
)]
impl Daemon {
    pub(super) async fn admit(&mut self, command: DaemonCommand) {
        let keys = self.supervisor.request_keys(&command.request);
        if self.is_blocked(&keys) {
            self.parked.push_back(command);
            return;
        }
        let names = self.supervisor.names_to_resolve(&command.request);
        if names.is_empty() {
            self.answer(command, &ResolvedSpecs::default()).await;
            return;
        }
        self.resolving.extend(keys.iter().cloned());
        resolve_in_background(
            command,
            keys,
            names,
            self.resolver.clone(),
            self.events.clone(),
        );
    }

    pub(super) async fn on_resolved(
        &mut self,
        command: DaemonCommand,
        keys: &[String],
        specs: &ResolvedSpecs,
    ) {
        self.answer(command, specs).await;
        for key in keys {
            self.resolving.remove(key);
        }
        let parked = std::mem::take(&mut self.parked);
        for waiting in parked {
            self.admit(waiting).await;
        }
    }

    async fn answer(&mut self, command: DaemonCommand, specs: &ResolvedSpecs) {
        let DaemonCommand {
            request,
            reply,
            span: caller,
        } = command;
        let span = command_span(&caller, &request);
        let outcome = self
            .handle_resolved(request, specs)
            .instrument(span.clone())
            .await;
        if let Err(failure) = &outcome {
            fail_span(&span, failure.error_type());
        }
        reply.send(outcome).ok();
    }

    fn is_blocked(&self, keys: &[String]) -> bool {
        let touches = |names: &[String]| names.iter().any(|name| keys.contains(name));
        keys.iter().any(|key| self.resolving.contains(key))
            || self
                .parked
                .iter()
                .any(|parked| touches(&self.supervisor.request_keys(&parked.request)))
    }
}

#[derive(Clone, Debug)]
pub struct Resolver {
    pub specs: Arc<SpecSource>,
    pub permits: Arc<Semaphore>,
}

impl Resolver {
    pub async fn resolve(&self, names: Vec<String>) -> ResolvedSpecs {
        let tasks: Vec<_> = names
            .into_iter()
            .map(|name| {
                let specs = Arc::clone(&self.specs);
                let permits = Arc::clone(&self.permits);
                let prepared = async move {
                    let _permit = permits
                        .acquire_owned()
                        .await
                        .expect("internal error: the resolve semaphore is never closed");
                    let resolved = specs.prepare(&name).await;
                    (name, resolved)
                };
                tokio::spawn(prepared.in_current_span())
            })
            .collect();
        let mut resolved = Vec::with_capacity(tasks.len());
        for task in tasks {
            resolved.push(
                task.await
                    .expect("internal error: resolving a declaration never panics"),
            );
        }
        ResolvedSpecs::new(resolved)
    }
}

fn resolve_in_background(
    command: DaemonCommand,
    keys: Vec<String>,
    names: Vec<String>,
    resolver: Resolver,
    events: mpsc::Sender<DaemonEvent>,
) {
    let caller = command.span.clone();
    tokio::spawn(async move {
        let specs = resolver.resolve(names).instrument(caller).await;
        events
            .send(DaemonEvent::Resolved {
                command,
                keys,
                specs,
            })
            .await
            .ok();
    });
}

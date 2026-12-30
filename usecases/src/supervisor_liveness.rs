use tracing::Instrument as _;

use crate::{
    Ports,
    alert::AlertKind,
    persist::save_table,
    ports::Readiness,
    query::{is_online, liveness_watch_list, record_liveness, settle_stability},
    span::liveness_restart_span,
    supervision::SupervisionEffect,
    supervisor::Supervisor,
    supervisor_log::{log_failure, log_liveness_failure, log_stability_settled},
};

#[expect(
    clippy::multiple_inherent_impl,
    reason = "the liveness orchestration lives in its own file to keep supervisor.rs under the size cap"
)]
impl Supervisor {
    pub async fn on_liveness_sample(
        &mut self,
        interval_ms: u64,
        ports: &impl Ports,
    ) -> Vec<SupervisionEffect> {
        let mut effects = vec![SupervisionEffect::ScheduleLivenessSample {
            delay_ms: interval_ms,
        }];
        for watch in liveness_watch_list(&self.table) {
            effects.push(SupervisionEffect::ProbeLiveness {
                generation: self.timers.current_generation(&watch.name),
                name: watch.name,
                probe: watch.probe,
            });
        }
        self.settle_the_stable(ports).await;
        effects
    }

    pub async fn on_liveness_checked(
        &mut self,
        name: &str,
        generation: u64,
        verdict: &Readiness,
        threshold: u32,
        ports: &impl Ports,
    ) -> Vec<SupervisionEffect> {
        let mut effects = Vec::new();
        if !self.timers.is_current(name, generation) || !is_online(&self.table, name) {
            return effects;
        }
        let record = self
            .table
            .find_by_name_mut(name)
            .expect("internal error: the online guard checked the record");
        if !record_liveness(record, verdict, threshold) {
            return effects;
        }
        let span = liveness_restart_span(name);
        span.in_scope(|| log_liveness_failure(name, threshold));
        self.restart_unhealthy(name, AlertKind::LivenessKilled, ports, &mut effects)
            .instrument(span)
            .await;
        effects
    }

    async fn settle_the_stable(&mut self, ports: &impl Ports) {
        let settled = settle_stability(&mut self.table, ports.now_ms());
        if settled.is_empty() {
            return;
        }
        for name in &settled {
            log_stability_settled(name);
        }
        if let Err(error) = save_table(&self.table, ports).await {
            log_failure("settle_stability", None, &error);
        }
    }
}

#[cfg(test)]
#[path = "tests/supervisor_alert_tests.rs"]
mod alert_tests;
#[cfg(test)]
#[path = "tests/supervisor_liveness_tests.rs"]
mod tests;

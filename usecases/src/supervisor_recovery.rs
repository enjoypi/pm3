use crate::{
    Ports,
    alert::AlertKind,
    query::{armed_schedule_names, hand_to_the_breaker, has_settled, overdue_restarts},
    restart::restart_app,
    resurrect::{ResurrectReport, resurrect},
    selector::AppSelector,
    supervise::{ExitAction, classify_launch_failure},
    supervision::SupervisionEffect,
    supervisor::Supervisor,
    supervisor_log::log_failure,
};

#[expect(
    clippy::multiple_inherent_impl,
    reason = "the recovery orchestration lives in its own file to keep supervisor.rs under the size cap"
)]
impl Supervisor {
    pub async fn resurrect_saved(
        &mut self,
        ports: &impl Ports,
    ) -> crate::Result<Vec<SupervisionEffect>> {
        let mut effects = Vec::new();
        let ResurrectReport {
            outcomes,
            pending,
            failed,
        } = resurrect(&mut self.table, &self.logs_dir, self.kill_timeout_ms, ports).await?;
        self.watch_all(&outcomes, &mut effects);
        self.register_waiters(pending);
        let now_ms = ports.now_ms();
        for (name, delay_ms) in overdue_restarts(&self.table, now_ms) {
            effects.push(self.queue_restart(&name, delay_ms));
        }
        for name in &failed {
            self.launch_failed(name, now_ms, &mut effects);
        }
        for name in armed_schedule_names(&self.table) {
            self.arm_timer(&name, ports, &mut effects);
        }
        Ok(effects)
    }

    pub(crate) async fn restart_now(
        &mut self,
        name: &str,
        ports: &impl Ports,
        effects: &mut Vec<SupervisionEffect>,
    ) {
        self.cancel_restart(name, effects);
        let attempt = restart_app(
            &mut self.table,
            &AppSelector::Name(name.to_string()),
            &self.logs_dir,
            ports,
        )
        .await;
        match attempt {
            Ok(outcome) => {
                let restarted = self.dispatch_restart(outcome, effects);
                self.arm_timer(&restarted, ports, effects);
                self.release_if_online(&restarted, ports, effects).await;
            }
            Err(error) => {
                log_failure("restart", Some(name), &error);
                self.launch_failed(name, ports.now_ms(), effects);
                self.arm_timer(name, ports, effects);
            }
        }
    }

    pub(crate) async fn restart_unhealthy(
        &mut self,
        name: &str,
        kind: AlertKind,
        ports: &impl Ports,
        effects: &mut Vec<SupervisionEffect>,
    ) {
        effects.extend(self.alerts.fire(name, kind, ports.now_ms()));
        self.restart_now(name, ports, effects).await;
        hand_to_the_breaker(
            self.table
                .find_by_name_mut(name)
                .expect("internal error: a restart keeps the record in the table"),
        );
    }

    pub(crate) fn launch_failed(
        &mut self,
        name: &str,
        now_ms: u64,
        effects: &mut Vec<SupervisionEffect>,
    ) {
        effects.extend(self.alerts.fire(name, AlertKind::LaunchFailed, now_ms));
        if !has_settled(&self.table, name) {
            return;
        }
        match classify_launch_failure(&mut self.table, name, now_ms) {
            ExitAction::RestartAfter { delay_ms } => {
                effects.push(self.queue_restart(name, delay_ms));
            }
            ExitAction::Settled { .. } => {
                self.fail_downstream(name);
            }
        }
    }
}

#[cfg(test)]
#[path = "tests/supervisor_recovery_tests.rs"]
mod tests;

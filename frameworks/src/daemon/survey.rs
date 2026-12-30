use std::{sync::Arc, time::Duration};

use adapters::{ProcessProbe as _, ProcessView};
use tokio::{
    sync::{mpsc, oneshot},
    time::{MissedTickBehavior, interval},
};

use super::{events::DaemonEvent, ports::DaemonPorts};
use crate::telemetry::Fleet;

pub async fn survey_every(
    period: Duration,
    events: mpsc::Sender<DaemonEvent>,
    ports: Arc<DaemonPorts>,
) {
    let fleet = Fleet::observed_every(period);
    let mut ticks = interval(period);
    ticks.set_missed_tick_behavior(MissedTickBehavior::Delay);
    loop {
        ticks.tick().await;
        let Some(views) = ask_for_views(&events).await else {
            return;
        };
        fleet.store(sampled(views, &ports).await);
    }
}

async fn ask_for_views(events: &mpsc::Sender<DaemonEvent>) -> Option<Vec<ProcessView>> {
    let (reply, answer) = oneshot::channel();
    events.send(DaemonEvent::Survey(reply)).await.ok();
    answer.await.ok()
}

async fn sampled(views: Vec<ProcessView>, ports: &DaemonPorts) -> Vec<ProcessView> {
    let pids: Vec<u32> = views.iter().filter_map(|view| view.pid).collect();
    let samples = ports.resource_usage(&pids).await;
    views
        .into_iter()
        .map(|view| view.with_sample(&samples))
        .collect()
}

#[cfg(test)]
#[path = "../tests/daemon_survey_tests.rs"]
mod tests;

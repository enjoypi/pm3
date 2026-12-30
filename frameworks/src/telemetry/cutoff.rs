use std::{
    sync::{Condvar, Mutex, MutexGuard, PoisonError},
    time::{Duration, Instant},
};

#[derive(Debug, Default)]
pub struct Cutoff {
    at: Mutex<Option<Instant>>,
    moved: Condvar,
}

impl Cutoff {
    pub fn set(&self, at: Instant) {
        *self.lock() = Some(at);
        self.moved.notify_all();
    }

    pub fn remaining(&self) -> Duration {
        self.lock().map_or(Duration::MAX, |at| {
            at.saturating_duration_since(Instant::now())
        })
    }

    pub fn pause(&self, wait: Duration) {
        let at = self.lock();
        let before = *at;
        drop(
            self.moved
                .wait_timeout_while(at, wait, |now| *now == before)
                .map_err(PoisonError::into_inner),
        );
    }

    fn lock(&self) -> MutexGuard<'_, Option<Instant>> {
        self.at.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[cfg(test)]
#[path = "../tests/telemetry_cutoff_tests.rs"]
mod tests;

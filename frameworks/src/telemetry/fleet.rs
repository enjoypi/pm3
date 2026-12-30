use std::{
    sync::{Arc, Mutex, PoisonError},
    time::{Duration, Instant},
};

use adapters::{ProcessStatus, ProcessView};
use opentelemetry::{KeyValue, global, metrics::Meter};

use super::export::scope;

const APP_NAME: &str = "pm3.app.name";
const APP_STATE: &str = "pm3.app.state";
const BYTES_PER_KIB: u64 = 1024;
const TENTHS_OF_A_PERCENT_PER_CPU: f64 = 1000.0;
const PERIODS_BEFORE_STALE: u32 = 2;

#[derive(Debug)]
struct Survey {
    taken: Instant,
    apps: Vec<ProcessView>,
}

#[derive(Clone, Debug)]
pub struct Fleet {
    last: Arc<Mutex<Option<Arc<Survey>>>>,
    lifetime: Duration,
}

impl Fleet {
    pub fn observed_every(period: Duration) -> Self {
        let fleet = Self {
            last: Arc::default(),
            lifetime: period * PERIODS_BEFORE_STALE,
        };
        fleet.register(&global::meter_with_scope(scope()));
        fleet
    }

    pub fn store(&self, apps: Vec<ProcessView>) {
        let survey = Survey {
            taken: Instant::now(),
            apps,
        };
        *self.last.lock().unwrap_or_else(PoisonError::into_inner) = Some(Arc::new(survey));
    }

    fn fresh(&self) -> Option<Arc<Survey>> {
        let last = self
            .last
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        last.filter(|survey| survey.taken.elapsed() < self.lifetime)
    }

    fn each(&self, observe: &mut dyn FnMut(&ProcessView, KeyValue)) {
        for app in self.fresh().iter().flat_map(|survey| &survey.apps) {
            observe(app, KeyValue::new(APP_NAME, app.name.clone()));
        }
    }

    fn register(&self, meter: &Meter) {
        self.register_counts(meter);
        self.register_usage(meter);
    }

    fn register_counts(&self, meter: &Meter) {
        let states = self.clone();
        meter
            .i64_observable_up_down_counter("pm3.app.status")
            .with_unit("{app}")
            .with_description("1 for the state a managed app is in, 0 for every other state.")
            .with_callback(move |observer| {
                states.each(&mut |app, name| {
                    for state in ProcessStatus::ALL {
                        let state_name = KeyValue::new(APP_STATE, state.as_str());
                        observer
                            .observe(i64::from(app.status == state), &[name.clone(), state_name]);
                    }
                });
            })
            .build();
        let restarts = self.clone();
        meter
            .i64_observable_up_down_counter("pm3.app.restart.count")
            .with_unit("{restart}")
            .with_description("Restarts of a managed app since its counters were last reset.")
            .with_callback(move |observer| {
                restarts
                    .each(&mut |app, name| observer.observe(i64::from(app.restart_time), &[name]));
            })
            .build();
        let memory = self.clone();
        meter
            .i64_observable_up_down_counter("pm3.app.memory.usage")
            .with_unit("By")
            .with_description("Resident memory of a managed app and its children.")
            .with_callback(move |observer| {
                memory.each(&mut |app, name| {
                    if let Some(rss_kib) = app.rss_kib {
                        observer.observe((rss_kib * BYTES_PER_KIB).cast_signed(), &[name]);
                    }
                });
            })
            .build();
    }

    fn register_usage(&self, meter: &Meter) {
        let usage = self.clone();
        meter
            .f64_observable_gauge("pm3.app.cpu.usage")
            .with_unit("{cpu}")
            .with_description("CPUs a managed app and its children keep busy.")
            .with_callback(move |observer| {
                usage.each(&mut |app, name| {
                    if let Some(tenths) = app.cpu_tenths {
                        observer.observe(f64::from(tenths) / TENTHS_OF_A_PERCENT_PER_CPU, &[name]);
                    }
                });
            })
            .build();
        let uptimes = self.clone();
        meter
            .f64_observable_gauge("pm3.app.uptime")
            .with_unit("s")
            .with_description("Time since a managed app was last started.")
            .with_callback(move |observer| {
                uptimes.each(&mut |app, name| {
                    if let Some(uptime_ms) = app.uptime_ms {
                        let uptime = Duration::from_millis(uptime_ms);
                        observer.observe(uptime.as_secs_f64(), &[name]);
                    }
                });
            })
            .build();
    }
}

#[cfg(test)]
#[path = "../tests/telemetry_fleet_tests.rs"]
mod tests;

use std::fmt;

use tracing::{
    Event, Level, Metadata,
    field::{Field, Visit},
    level_filters::LevelFilter,
};
use tracing_subscriber::{
    filter::FilterFn,
    layer::{Context, Filter},
};

const SDK_TARGET: &str = "opentelemetry";
const SPAN_PREFIX: &str = "pm3.";
const AFTER_SHUTDOWN: &str = ".AfterShutdown";
const EXPORT_FAILED: &str = "Export.Failed.";
const EXPORT_ERROR: &str = ".ExportError";
const ERROR_FIELD: &str = "error";
const COURIER_REFUSAL: &str = "HTTP export failed";

pub fn own_spans() -> FilterFn {
    FilterFn::new(is_own_span as fn(&Metadata<'_>) -> bool).with_max_level_hint(LevelFilter::INFO)
}

pub fn own_events(level: LevelFilter) -> FilterFn<impl Fn(&Metadata<'_>) -> bool> {
    FilterFn::new(move |metadata: &Metadata<'_>| is_own_event(metadata, level))
        .with_max_level_hint(level)
}

fn is_own_span(metadata: &Metadata<'_>) -> bool {
    metadata.is_span()
        && *metadata.level() <= Level::INFO
        && metadata.name().starts_with(SPAN_PREFIX)
}

fn is_own_event(metadata: &Metadata<'_>, level: LevelFilter) -> bool {
    metadata.is_event() && *metadata.level() <= level && !is_from_sdk(metadata)
}

pub struct WorthLogging(pub LevelFilter);

impl<S> Filter<S> for WorthLogging {
    fn enabled(&self, metadata: &Metadata<'_>, _context: &Context<'_, S>) -> bool {
        self.wants(metadata)
    }

    fn event_enabled(&self, event: &Event<'_>, _context: &Context<'_, S>) -> bool {
        !repeats_the_courier(event)
    }

    fn max_level_hint(&self) -> Option<LevelFilter> {
        Some(self.0)
    }
}

impl WorthLogging {
    fn wants(&self, metadata: &Metadata<'_>) -> bool {
        metadata.is_event()
            && *metadata.level() <= self.0
            && (!is_from_sdk(metadata) || is_diagnosis(metadata))
    }
}

fn is_from_sdk(metadata: &Metadata<'_>) -> bool {
    metadata.target().starts_with(SDK_TARGET)
}

fn is_diagnosis(metadata: &Metadata<'_>) -> bool {
    let name = metadata.name();
    *metadata.level() <= Level::WARN
        && !name.ends_with(AFTER_SHUTDOWN)
        && !name.starts_with(EXPORT_FAILED)
}

fn repeats_the_courier(event: &Event<'_>) -> bool {
    let metadata = event.metadata();
    if !is_from_sdk(metadata) || !metadata.name().ends_with(EXPORT_ERROR) {
        return false;
    }
    let mut refusal = CourierRefusal(false);
    event.record(&mut refusal);
    refusal.0
}

struct CourierRefusal(bool);

impl Visit for CourierRefusal {
    fn record_debug(&mut self, field: &Field, value: &dyn fmt::Debug) {
        self.0 |= field.name() == ERROR_FIELD && format!("{value:?}").contains(COURIER_REFUSAL);
    }
}

#[cfg(test)]
#[path = "../tests/telemetry_filters_tests.rs"]
mod tests;

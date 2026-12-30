use adapters::{OTLP_TEMPORALITY_DELTA, OTLP_TEMPORALITY_LOW_MEMORY};
use opentelemetry_sdk::metrics::{Aggregation, Instrument, InstrumentKind, Stream, Temporality};

const EXPONENTIAL_MAX_SIZE: u32 = 160;
const EXPONENTIAL_MAX_SCALE: i8 = 20;

pub fn temporality_named(name: &str) -> Temporality {
    match name {
        OTLP_TEMPORALITY_DELTA => Temporality::Delta,
        OTLP_TEMPORALITY_LOW_MEMORY => Temporality::LowMemory,
        _ => Temporality::Cumulative,
    }
}

pub fn exponential_histogram(instrument: &Instrument) -> Option<Stream> {
    if instrument.kind() != InstrumentKind::Histogram {
        return None;
    }
    Stream::builder()
        .with_aggregation(Aggregation::Base2ExponentialHistogram {
            max_size: EXPONENTIAL_MAX_SIZE,
            max_scale: EXPONENTIAL_MAX_SCALE,
            record_min_max: true,
        })
        .build()
        .ok()
}

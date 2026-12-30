use std::{
    collections::BTreeMap,
    fmt::Debug,
    sync::{Arc, Mutex},
};

use tracing::{
    Subscriber,
    field::{Field, Visit},
    span::{Attributes, Id, Record},
    subscriber::DefaultGuard,
};
use tracing_subscriber::{
    Layer, Registry,
    layer::{Context, SubscriberExt as _},
    registry::LookupSpan,
};

#[derive(Clone, Debug)]
pub struct SeenSpan {
    pub name: &'static str,
    pub parent: Option<&'static str>,
    pub fields: BTreeMap<&'static str, String>,
}

impl SeenSpan {
    #[must_use]
    pub fn field(&self, name: &str) -> Option<&str> {
        self.fields.get(name).map(String::as_str)
    }
}

type Seen = Arc<Mutex<Vec<SeenSpan>>>;

pub struct SpanLog {
    seen: Seen,
    _guard: DefaultGuard,
}

impl SpanLog {
    #[must_use]
    pub fn start() -> Self {
        let seen = Seen::default();
        let recorder = Recorder(Arc::clone(&seen));
        Self {
            seen,
            _guard: tracing::subscriber::set_default(Registry::default().with(recorder)),
        }
    }

    #[must_use]
    pub fn spans(&self) -> Vec<SeenSpan> {
        self.seen.lock().expect("the span log").clone()
    }

    #[must_use]
    pub fn named(&self, name: &str) -> SeenSpan {
        let spans = self.spans();
        spans
            .iter()
            .find(|span| span.name == name)
            .cloned()
            .unwrap_or_else(|| panic!("no span is named {name}: {spans:?}"))
    }
}

struct Recorder(Seen);

#[derive(Clone, Copy)]
struct Slot(usize);

impl<S: Subscriber + for<'span> LookupSpan<'span>> Layer<S> for Recorder {
    fn on_new_span(&self, attributes: &Attributes<'_>, id: &Id, context: Context<'_, S>) {
        let span = context.span(id).expect("a new span is registered");
        let mut seen = SeenSpan {
            name: span.name(),
            parent: span.parent().map(|parent| parent.name()),
            fields: BTreeMap::new(),
        };
        attributes.record(&mut seen);
        let mut spans = self.0.lock().expect("the span log");
        span.extensions_mut().insert(Slot(spans.len()));
        spans.push(seen);
    }

    fn on_record(&self, id: &Id, values: &Record<'_>, context: Context<'_, S>) {
        let span = context.span(id).expect("a live span is registered");
        let slot = span.extensions().get::<Slot>().copied();
        let Slot(at) = slot.expect("a recorded span has its slot");
        let mut spans = self.0.lock().expect("the span log");
        values.record(spans.get_mut(at).expect("the slot is filled"));
    }
}

impl Visit for SeenSpan {
    fn record_str(&mut self, field: &Field, value: &str) {
        self.fields.insert(field.name(), value.to_string());
    }

    fn record_debug(&mut self, field: &Field, value: &dyn Debug) {
        self.fields.insert(field.name(), format!("{value:?}"));
    }
}

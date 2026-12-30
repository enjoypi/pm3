use std::{
    fmt::Write as _,
    io::{Read, Write},
    net::{TcpListener, TcpStream},
    sync::{Arc, Condvar, Mutex},
    time::Duration,
};

use opentelemetry_proto::tonic::{
    collector::{
        logs::v1::ExportLogsServiceRequest, metrics::v1::ExportMetricsServiceRequest,
        trace::v1::ExportTraceServiceRequest,
    },
    common::v1::{AnyValue, KeyValue, any_value::Value},
    logs::v1::{LogRecord, ResourceLogs},
    metrics::v1::{Metric, ResourceMetrics},
    trace::v1::{ResourceSpans, Span},
};
use prost::Message as _;

pub const LOGS_PATH: &str = "/v1/logs";
pub const TRACES_PATH: &str = "/v1/traces";
pub const METRICS_PATH: &str = "/v1/metrics";

const DELIVERY_BUDGET: Duration = Duration::from_secs(20);
const HEAD_END: &[u8] = b"\r\n\r\n";

pub trait Connection: Read + Write {}

impl<T: Read + Write> Connection for T {}

pub type Greeter = Box<dyn Fn(TcpStream) -> Box<dyn Connection> + Send>;

#[derive(Default)]
pub struct Inbox {
    deliveries: Mutex<Vec<Delivery>>,
    arrived: Condvar,
}

pub struct Collector {
    pub endpoint: String,
    pub inbox: Arc<Inbox>,
}

#[derive(Clone, Debug)]
pub struct Delivery {
    pub head: String,
    pub body: Vec<u8>,
}

impl Collector {
    pub fn answering(replies: Vec<Vec<u8>>) -> Self {
        Self::greeting("http", Box::new(|stream| Box::new(stream)), replies)
    }

    pub fn greeting(scheme: &str, greet: Greeter, replies: Vec<Vec<u8>>) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind the collector");
        let port = listener.local_addr().expect("local address").port();
        let inbox = Arc::new(Inbox::default());
        let filled = Arc::clone(&inbox);
        std::thread::spawn(move || serve(&listener, &greet, &replies, &filled));
        Self {
            endpoint: format!("{scheme}://127.0.0.1:{port}"),
            inbox,
        }
    }

    pub fn accepting() -> Self {
        Self::answering(vec![accepted()])
    }

    pub fn find<T>(&self, wanted: impl Fn(&[Delivery]) -> Option<T>) -> T {
        let mut found = None;
        let settled = self.inbox.arrived.wait_timeout_while(
            self.inbox.deliveries.lock().expect("the inbox"),
            DELIVERY_BUDGET,
            |deliveries| {
                found = wanted(deliveries);
                found.is_none()
            },
        );
        drop(settled);
        found.unwrap_or_else(|| panic!("the collector never got it: {:?}", self.deliveries()))
    }

    pub fn first(&self, count: usize) -> Vec<Delivery> {
        self.find(|deliveries| deliveries.get(..count).map(<[Delivery]>::to_vec))
    }

    pub fn deliveries(&self) -> Vec<Delivery> {
        self.inbox.deliveries.lock().expect("the inbox").clone()
    }

    pub fn find_log(&self, wanted: impl Fn(&LogRecord) -> bool) -> LogRecord {
        self.find(|deliveries| {
            deliveries
                .iter()
                .flat_map(Delivery::records)
                .find(|record| wanted(record))
        })
    }

    pub fn find_span(&self, wanted: impl Fn(&Span) -> bool) -> Span {
        self.find(|deliveries| {
            deliveries
                .iter()
                .flat_map(Delivery::spans)
                .find(|span| wanted(span))
        })
    }

    pub fn find_metric(&self, wanted: impl Fn(&Metric) -> bool) -> Metric {
        self.find(|deliveries| {
            deliveries
                .iter()
                .flat_map(Delivery::metrics)
                .find(|metric| wanted(metric))
        })
    }
}

impl Delivery {
    pub fn path(&self) -> &str {
        self.head.split(' ').nth(1).expect("a request target")
    }

    pub fn header(&self, wanted: &str) -> Option<String> {
        self.head
            .lines()
            .filter_map(|line| line.split_once(':'))
            .find(|(name, _value)| name.eq_ignore_ascii_case(wanted))
            .map(|(_name, value)| value.trim().to_string())
    }

    pub fn payload(&self) -> Vec<u8> {
        if self.header("content-encoding").as_deref() != Some("gzip") {
            return self.body.clone();
        }
        let mut plain = Vec::new();
        flate2::read::GzDecoder::new(self.body.as_slice())
            .read_to_end(&mut plain)
            .expect("a gzip body");
        plain
    }

    pub fn resource_logs(&self) -> Vec<ResourceLogs> {
        self.payload_on(LOGS_PATH).map_or_else(Vec::new, |body| {
            ExportLogsServiceRequest::decode(body.as_slice())
                .expect("the body is an otlp logs request")
                .resource_logs
        })
    }

    pub fn resource_spans(&self) -> Vec<ResourceSpans> {
        self.payload_on(TRACES_PATH).map_or_else(Vec::new, |body| {
            ExportTraceServiceRequest::decode(body.as_slice())
                .expect("the body is an otlp trace request")
                .resource_spans
        })
    }

    pub fn resource_metrics(&self) -> Vec<ResourceMetrics> {
        self.payload_on(METRICS_PATH).map_or_else(Vec::new, |body| {
            ExportMetricsServiceRequest::decode(body.as_slice())
                .expect("the body is an otlp metrics request")
                .resource_metrics
        })
    }

    pub fn records(&self) -> Vec<LogRecord> {
        self.resource_logs()
            .into_iter()
            .flat_map(|logs| logs.scope_logs)
            .flat_map(|scope| scope.log_records)
            .collect()
    }

    pub fn spans(&self) -> Vec<Span> {
        self.resource_spans()
            .into_iter()
            .flat_map(|spans| spans.scope_spans)
            .flat_map(|scope| scope.spans)
            .collect()
    }

    pub fn metrics(&self) -> Vec<Metric> {
        self.resource_metrics()
            .into_iter()
            .flat_map(|metrics| metrics.scope_metrics)
            .flat_map(|scope| scope.metrics)
            .collect()
    }

    fn payload_on(&self, path: &str) -> Option<Vec<u8>> {
        (self.path() == path).then(|| self.payload())
    }
}

pub fn value_of(attributes: &[KeyValue], key: &str) -> Option<Value> {
    attributes
        .iter()
        .find(|attribute| attribute.key == key)
        .and_then(|attribute| attribute.value.as_ref())
        .and_then(|any| any.value.clone())
}

pub fn text_of(attributes: &[KeyValue], key: &str) -> Option<String> {
    match value_of(attributes, key) {
        Some(Value::StringValue(text)) => Some(text),
        _ => None,
    }
}

pub fn int_of(attributes: &[KeyValue], key: &str) -> Option<i64> {
    match value_of(attributes, key) {
        Some(Value::IntValue(number)) => Some(number),
        _ => None,
    }
}

pub fn string_of(value: Option<&AnyValue>) -> Option<String> {
    match value.and_then(|any| any.value.as_ref()) {
        Some(Value::StringValue(text)) => Some(text.clone()),
        _ => None,
    }
}

pub fn hex(id: &[u8]) -> String {
    id.iter().fold(String::new(), |mut hex, byte| {
        let _ = write!(hex, "{byte:02x}");
        hex
    })
}

pub fn accepted() -> Vec<u8> {
    reply("200 OK", "", &[])
}

pub fn reply(status: &str, headers: &str, body: &[u8]) -> Vec<u8> {
    let head = format!(
        "HTTP/1.1 {status}\r\nConnection: close\r\nContent-Length: {}\r\n{headers}\r\n",
        body.len()
    );
    [head.as_bytes(), body].concat()
}

pub fn closed_endpoint() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").expect("reserve a port");
    let port = listener.local_addr().expect("local address").port();
    format!("http://127.0.0.1:{port}")
}

fn serve(listener: &TcpListener, greet: &Greeter, replies: &[Vec<u8>], inbox: &Inbox) {
    let mut turn = 0;
    while let Ok((stream, _peer)) = listener.accept() {
        let mut connection = greet(stream);
        let Some(delivery) = read_delivery(connection.as_mut()) else {
            continue;
        };
        let answer = replies.get(turn).or_else(|| replies.last());
        turn += 1;
        inbox.deliveries.lock().expect("the inbox").push(delivery);
        inbox.arrived.notify_all();
        connection
            .write_all(answer.expect("a scripted reply"))
            .and_then(|()| connection.flush())
            .ok();
    }
}

fn read_delivery(connection: &mut dyn Connection) -> Option<Delivery> {
    let mut received = Vec::new();
    let head_len = loop {
        if let Some(at) = received
            .windows(HEAD_END.len())
            .position(|window| window == HEAD_END)
        {
            break at + HEAD_END.len();
        }
        let mut chunk = [0_u8; 4096];
        let count = connection
            .read(&mut chunk)
            .ok()
            .filter(|count| *count > 0)?;
        received.extend(chunk.iter().take(count));
    };
    let body = received.split_off(head_len);
    let head = String::from_utf8(received).expect("an ascii request head");
    let mut delivery = Delivery { head, body };
    let length: usize = delivery
        .header("content-length")
        .and_then(|value| value.parse().ok())?;
    let mut rest = vec![0_u8; length - delivery.body.len()];
    connection.read_exact(&mut rest).ok()?;
    delivery.body.append(&mut rest);
    Some(delivery)
}

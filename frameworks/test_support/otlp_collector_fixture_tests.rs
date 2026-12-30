use std::{
    io::{Read as _, Write as _},
    net::{TcpListener, TcpStream},
    sync::mpsc::{Receiver, Sender, channel},
    time::Duration,
};

use opentelemetry_proto::tonic::{
    collector::logs::v1::ExportLogsServiceRequest,
    common::v1::{AnyValue, KeyValue, any_value::Value},
    logs::v1::{LogRecord, ResourceLogs},
};
use prost::Message as _;

const DELIVERY_BUDGET: Duration = Duration::from_secs(20);
const HEAD_END: &[u8] = b"\r\n\r\n";

pub struct Collector {
    pub endpoint: String,
    pub deliveries: Receiver<Delivery>,
}

pub struct Delivery {
    pub head: String,
    pub body: Vec<u8>,
}

impl Collector {
    pub fn answering(replies: Vec<Vec<u8>>) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind the collector");
        let endpoint = endpoint_of(&listener);
        let (sender, deliveries) = channel();
        std::thread::spawn(move || serve(&listener, &replies, &sender));
        Self {
            endpoint,
            deliveries,
        }
    }

    pub fn accepting() -> Self {
        Self::answering(vec![reply("200 OK", "", &[])])
    }

    pub fn next_delivery(&self) -> Delivery {
        self.deliveries
            .recv_timeout(DELIVERY_BUDGET)
            .expect("the collector should have received a batch")
    }

    pub fn is_idle(&self) -> bool {
        self.deliveries.try_recv().is_err()
    }
}

impl Delivery {
    pub fn resource_logs(&self) -> Vec<ResourceLogs> {
        ExportLogsServiceRequest::decode(self.body.as_slice())
            .expect("the body is an otlp logs request")
            .resource_logs
    }

    pub fn records(&self) -> Vec<LogRecord> {
        self.resource_logs()
            .into_iter()
            .flat_map(|logs| logs.scope_logs)
            .flat_map(|scope| scope.log_records)
            .collect()
    }
}

pub fn text_of(attributes: &[KeyValue], key: &str) -> Option<String> {
    attributes
        .iter()
        .find(|attribute| attribute.key == key)
        .and_then(|attribute| string_of(attribute.value.as_ref()))
}

pub fn string_of(value: Option<&AnyValue>) -> Option<String> {
    if let Some(Value::StringValue(text)) = value.and_then(|any| any.value.as_ref()) {
        return Some(text.clone());
    }
    None
}

pub fn reply(status: &str, headers: &str, body: &[u8]) -> Vec<u8> {
    let head = format!(
        "HTTP/1.1 {status}\r\nConnection: close\r\nContent-Length: {}\r\n{headers}\r\n",
        body.len()
    );
    [head.as_bytes(), body].concat()
}

pub fn endpoint_of(listener: &TcpListener) -> String {
    let port = listener.local_addr().expect("local address").port();
    format!("http://127.0.0.1:{port}/v1/logs")
}

pub fn closed_endpoint() -> String {
    endpoint_of(&TcpListener::bind("127.0.0.1:0").expect("reserve a port"))
}

fn serve(listener: &TcpListener, replies: &[Vec<u8>], sender: &Sender<Delivery>) {
    let mut turn = 0;
    while let Ok((mut stream, _peer)) = listener.accept() {
        let Some(delivery) = read_delivery(&mut stream) else {
            continue;
        };
        let answer = replies.get(turn).or_else(|| replies.last());
        turn += 1;
        sender.send(delivery).ok();
        stream
            .write_all(answer.expect("a scripted reply"))
            .expect("answer the exporter");
    }
}

fn read_delivery(stream: &mut TcpStream) -> Option<Delivery> {
    let mut received = Vec::new();
    let head_len = loop {
        if let Some(at) = received
            .windows(HEAD_END.len())
            .position(|window| window == HEAD_END)
        {
            break at + HEAD_END.len();
        }
        let mut chunk = [0_u8; 4096];
        let count = stream.read(&mut chunk).ok().filter(|count| *count > 0)?;
        received.extend(chunk.iter().take(count));
    };
    let mut body = received.split_off(head_len);
    let head = String::from_utf8(received).expect("an ascii request head");
    let missing = body_len(&head) - body.len();
    let mut rest = vec![0_u8; missing];
    stream.read_exact(&mut rest).ok()?;
    body.append(&mut rest);
    Some(Delivery { head, body })
}

fn body_len(head: &str) -> usize {
    head.lines()
        .filter_map(|line| line.split_once(':'))
        .find(|(name, _value)| name.eq_ignore_ascii_case("content-length"))
        .and_then(|(_name, value)| value.trim().parse().ok())
        .expect("a content length")
}

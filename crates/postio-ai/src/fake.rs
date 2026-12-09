//! The fake transport every default test runs the client against, so no default test opens a
//! connection, loopback included.

use std::collections::VecDeque;
use std::io::{self, Read, Write};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use postio_config::ModelEndpoint;
use serde_json::{Value, json};

use crate::transport::{Stream, Transport};

#[derive(Debug, Clone, PartialEq)]
pub enum Reply {
    Content(String),
    Embedding(Vec<f32>),
    Status(u16),
    Refused,
}

impl Reply {
    pub fn content(content: impl Into<String>) -> Self {
        Reply::Content(content.into())
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Request {
    pub method: String,
    pub path: String,
    pub host: String,
    pub body: Value,
}

impl Request {
    pub fn data(&self) -> &str {
        self.body["messages"][1]["content"]
            .as_str()
            .unwrap_or_default()
    }
}

type Answerer = dyn Fn(&Request) -> Reply + Send + Sync;

#[derive(Clone)]
pub struct FakeRuntime {
    answer: Arc<Answerer>,
    refusing: bool,
    state: Arc<Mutex<State>>,
}

#[derive(Default)]
struct State {
    connections: usize,
    requests: Vec<Request>,
    queued: VecDeque<Reply>,
}

impl std::fmt::Debug for FakeRuntime {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FakeRuntime").finish_non_exhaustive()
    }
}

impl FakeRuntime {
    pub fn new(answer: impl Fn(&Request) -> Reply + Send + Sync + 'static) -> Self {
        Self {
            answer: Arc::new(answer),
            refusing: false,
            state: Arc::default(),
        }
    }

    pub fn always(reply: Reply) -> Self {
        let refusing = reply == Reply::Refused;
        Self {
            refusing,
            ..Self::new(move |_| reply.clone())
        }
    }

    pub fn replying(replies: impl IntoIterator<Item = Reply>) -> Self {
        let runtime = Self::refusing();
        runtime
            .state
            .lock()
            .expect("never poisoned")
            .queued
            .extend(replies);
        runtime
    }

    pub fn refusing() -> Self {
        Self::always(Reply::Refused)
    }

    pub fn connections(&self) -> usize {
        self.state.lock().expect("never poisoned").connections
    }

    pub fn requests(&self) -> Vec<Request> {
        self.state.lock().expect("never poisoned").requests.clone()
    }

    fn next_reply(&self, request: Option<&Request>) -> Reply {
        let queued = self
            .state
            .lock()
            .expect("never poisoned")
            .queued
            .pop_front();
        match (queued, request) {
            (Some(reply), _) => reply,
            (None, Some(request)) => (self.answer)(request),
            (None, None) => Reply::Status(400),
        }
    }
}

impl Transport for FakeRuntime {
    fn connect(&self, _: &ModelEndpoint, _: Instant) -> io::Result<Box<dyn Stream>> {
        self.state.lock().expect("never poisoned").connections += 1;
        let refuses = {
            let mut state = self.state.lock().expect("never poisoned");
            match state.queued.front() {
                Some(Reply::Refused) => {
                    state.queued.pop_front();
                    true
                }
                Some(_) => false,
                None => self.refusing,
            }
        };
        if refuses {
            return Err(io::Error::from(io::ErrorKind::ConnectionRefused));
        }
        Ok(Box::new(FakeStream {
            runtime: self.clone(),
            written: Vec::new(),
            reply: None,
            at: 0,
        }))
    }
}

struct FakeStream {
    runtime: FakeRuntime,
    written: Vec<u8>,
    reply: Option<Vec<u8>>,
    at: usize,
}

impl Write for FakeStream {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.written.extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Read for FakeStream {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.reply.is_none() {
            let request = parse(&self.written);
            let reply = self.runtime.next_reply(request.as_ref());
            if let Some(request) = request {
                self.runtime
                    .state
                    .lock()
                    .expect("never poisoned")
                    .requests
                    .push(request);
            }
            self.reply = Some(response(&reply));
        }
        let reply = self.reply.as_deref().unwrap_or_default();
        let left = &reply[self.at..];
        let n = left.len().min(buf.len());
        buf[..n].copy_from_slice(&left[..n]);
        self.at += n;
        Ok(n)
    }
}

fn parse(written: &[u8]) -> Option<Request> {
    let text = std::str::from_utf8(written).ok()?;
    let (head, body) = text.split_once("\r\n\r\n")?;
    let mut lines = head.lines();
    let mut start = lines.next()?.split_whitespace();
    let method = start.next()?.to_owned();
    let path = start.next()?.to_owned();
    let host = lines
        .filter_map(|line| line.split_once(':'))
        .find(|(name, _)| name.eq_ignore_ascii_case("host"))
        .map(|(_, value)| value.trim().to_owned())
        .unwrap_or_default();
    Some(Request {
        method,
        path,
        host,
        body: serde_json::from_str(body).ok()?,
    })
}

fn response(reply: &Reply) -> Vec<u8> {
    let (status, body) = match reply {
        Reply::Content(content) => (
            "200 OK".to_owned(),
            json!({
                "object": "chat.completion",
                "choices": [{
                    "index": 0,
                    "message": { "role": "assistant", "content": content },
                    "finish_reason": "stop",
                }],
            })
            .to_string(),
        ),
        Reply::Embedding(vector) => (
            "200 OK".to_owned(),
            json!({ "object": "list", "data": [{ "index": 0, "embedding": vector }] }).to_string(),
        ),
        Reply::Status(code) => (
            format!("{code} Refused"),
            json!({ "error": { "message": "no" } }).to_string(),
        ),
        Reply::Refused => ("503 Service Unavailable".to_owned(), String::new()),
    };
    format!(
        "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
    .into_bytes()
}

#[derive(Debug, Clone, PartialEq)]
pub struct SystemAsk {
    pub instructions: String,
    pub data: String,
    pub schema: Value,
    pub image: Option<(String, usize)>,
}

#[derive(Debug, Clone)]
pub struct FakeSystemModel {
    images: Arc<std::sync::atomic::AtomicBool>,
    available: Arc<std::sync::atomic::AtomicBool>,
    state: Arc<Mutex<SystemState>>,
}

#[derive(Debug, Default)]
struct SystemState {
    asks: Vec<SystemAsk>,
    queued: VecDeque<Result<String, crate::SystemRefusal>>,
    rest: Option<Result<String, crate::SystemRefusal>>,
}

impl FakeSystemModel {
    pub fn always(reply: Result<String, crate::SystemRefusal>) -> Self {
        let model = Self {
            images: Arc::default(),
            available: Arc::new(std::sync::atomic::AtomicBool::new(true)),
            state: Arc::default(),
        };
        model.state.lock().expect("never poisoned").rest = Some(reply);
        model
    }

    pub fn replying(
        replies: impl IntoIterator<Item = Result<String, crate::SystemRefusal>>,
    ) -> Self {
        let model = Self::always(Err(crate::SystemRefusal::Unavailable));
        model
            .state
            .lock()
            .expect("never poisoned")
            .queued
            .extend(replies);
        model
    }

    #[doc(hidden)]
    pub fn taking_images(self, images: bool) -> Self {
        self.images
            .store(images, std::sync::atomic::Ordering::SeqCst);
        self
    }

    #[doc(hidden)]
    pub fn set_available(&self, available: bool) {
        self.available
            .store(available, std::sync::atomic::Ordering::SeqCst);
    }

    pub fn asks(&self) -> Vec<SystemAsk> {
        self.state.lock().expect("never poisoned").asks.clone()
    }
}

impl FakeSystemModel {
    fn answer(
        &self,
        instructions: &str,
        data: &str,
        schema: &Value,
        image: Option<(String, usize)>,
    ) -> Result<String, crate::SystemRefusal> {
        let mut state = self.state.lock().expect("never poisoned");
        state.asks.push(SystemAsk {
            instructions: instructions.to_owned(),
            data: data.to_owned(),
            schema: schema.clone(),
            image,
        });
        match state.queued.pop_front() {
            Some(reply) => reply,
            None => state
                .rest
                .clone()
                .unwrap_or(Err(crate::SystemRefusal::Unavailable)),
        }
    }
}

impl crate::SystemModel for FakeSystemModel {
    fn ask(
        &self,
        instructions: &str,
        data: &str,
        schema: &Value,
        _: std::time::Duration,
    ) -> Result<String, crate::SystemRefusal> {
        self.answer(instructions, data, schema, None)
    }

    fn takes_images(&self) -> bool {
        self.images.load(std::sync::atomic::Ordering::SeqCst)
    }

    fn ask_with_image(
        &self,
        instructions: &str,
        data: &str,
        schema: &Value,
        image: crate::Image<'_>,
        _: std::time::Duration,
    ) -> Result<String, crate::SystemRefusal> {
        self.answer(
            instructions,
            data,
            schema,
            Some((image.mime.to_owned(), image.bytes.len())),
        )
    }

    fn is_available(&self) -> bool {
        self.available.load(std::sync::atomic::Ordering::SeqCst)
    }

    fn identity(&self) -> String {
        "a fake system model".to_owned()
    }
}

type Embeds = dyn Fn(&str) -> Option<crate::Embedding> + Send + Sync;

#[derive(Clone)]
pub struct FakeSystemEmbedding {
    family: String,
    answer: Arc<Embeds>,
    asked: Arc<Mutex<Vec<String>>>,
}

impl std::fmt::Debug for FakeSystemEmbedding {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("FakeSystemEmbedding")
    }
}

impl FakeSystemEmbedding {
    pub fn new(
        family: &str,
        answer: impl Fn(&str) -> Option<crate::Embedding> + Send + Sync + 'static,
    ) -> Self {
        Self {
            family: family.to_owned(),
            answer: Arc::new(answer),
            asked: Arc::default(),
        }
    }

    pub fn asked(&self) -> Vec<String> {
        self.asked.lock().expect("never poisoned").clone()
    }
}

impl crate::SystemEmbedding for FakeSystemEmbedding {
    fn embed(&self, text: &str) -> Option<crate::Embedding> {
        self.asked
            .lock()
            .expect("never poisoned")
            .push(text.to_owned());
        (self.answer)(text)
    }

    fn family(&self) -> String {
        self.family.clone()
    }
}

use std::net::IpAddr;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use base64::{engine::general_purpose::STANDARD, Engine};
use reqwest::{Client, Url};
use serde::Deserialize;
use serde_json::json;
use tokio::sync::watch;

use crate::{Config, Error, Result};

const MAX_EVENT: usize = 1024 * 1024;
const MAX_OUTPUT: usize = 128 * 1024;
const DEFAULT_PROMPT: &str = include_str!("../../../system_prompt.txt");
const USER_TEMPLATE_PROMPT: &str = concat!(
    "Inspect ALL attached screenshots carefully (the right-hand code editor, ",
    "the left problem statement, and any visible verdicts or compiler errors). ",
    "Read every starter class, method name, parameter type, and field name ",
    "letter-by-letter (exact uppercase/lowercase, exact single vs double letters; ",
    "do NOT autocorrect platform typos). If a compiler error says ",
    "`has no member named 'X'; did you mean 'Y'?`, use `X` verbatim and reject `Y`. ",
    "Return a complete pasteable file (plus required headers, matching std:: usage), ",
    "verify compile safety and edge cases, and ALWAYS return `Template:`, ",
    "`Approach:`, `Complexity:`, and the full ```cpp `Solution:` code block ",
    "(never skip code just because a scrollbar is shown; use `Diagnosis:` on ",
    "failures, or `Need more info:` only if essential types/text are completely missing)."
);

pub enum InferenceEvent {
    Delta(String),
    Finished {
        tokens: Option<u64>,
        elapsed: Duration,
    },
    Failed(Error),
}

pub struct Inference {
    next: watch::Sender<Option<Arc<Request>>>,
}

struct Request {
    shots: Vec<Arc<[u8]>>,
    emit: Box<dyn Fn(InferenceEvent) + Send + Sync>,
}

enum Provider {
    Mock,
    Live {
        client: Client,
        endpoint: Url,
        model: String,
        prompt_path: PathBuf,
        api_key: Option<String>,
    },
}

impl Inference {
    /// Validate the configured inference path without contacting the endpoint.
    pub fn check(config: &Config) -> Result<()> {
        if !config.mock {
            api_key(
                &endpoint(&config.api_base_url)?,
                config.effective_api_key().as_deref(),
            )?;
        }
        Ok(())
    }

    pub fn new(config: &Config, prompt_path: PathBuf) -> Result<Self> {
        let provider = if config.mock {
            Provider::Mock
        } else {
            let client = Client::builder()
                .redirect(reqwest::redirect::Policy::none())
                .retry(reqwest::retry::never())
                .timeout(Duration::from_secs(30))
                .build()
                .map_err(|_| Error::new("Could not configure the inference client"))?;
            Provider::Live {
                client,
                endpoint: endpoint(&config.api_base_url)?,
                model: config.model.clone(),
                prompt_path,
                api_key: config.effective_api_key(),
            }
        };
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|error| Error::new(format!("Could not start inference runtime. {error}")))?;
        let (next, receive) = watch::channel(None);
        std::thread::Builder::new()
            .name("finalsight-inference".into())
            .spawn(move || runtime.block_on(run_worker(provider, receive)))
            .map_err(|error| Error::new(format!("Could not start inference worker. {error}")))?;
        Ok(Self { next })
    }

    pub fn start(
        &self,
        shots: Vec<Arc<[u8]>>,
        emit: impl Fn(InferenceEvent) + Send + Sync + 'static,
    ) -> Result<()> {
        if shots.is_empty() {
            return Err(Error::new("Capture a shot before starting inference"));
        }
        self.next
            .send(Some(Arc::new(Request {
                shots,
                emit: Box::new(emit),
            })))
            .map_err(|_| Error::new("Inference worker is unavailable"))
    }

    pub fn cancel(&self) {
        self.next.send_replace(None);
    }
}

async fn run_worker(provider: Provider, mut receive: watch::Receiver<Option<Arc<Request>>>) {
    loop {
        let request = receive.borrow_and_update().clone();
        if let Some(request) = request {
            tokio::select! {
                biased;
                next = receive.changed() => {
                    if next.is_err() { break; }
                    continue;
                }
                () = stream(&provider, &request) => {}
            }
        }
        if receive.changed().await.is_err() {
            break;
        }
    }
}

async fn stream(provider: &Provider, request: &Request) {
    let started = Instant::now();
    let mut output = Output::new(&request.emit);
    let result = match provider {
        Provider::Mock => mock_stream(&mut output).await,
        Provider::Live {
            client,
            endpoint,
            model,
            prompt_path,
            api_key,
        } => {
            live_stream(
                client,
                endpoint,
                model,
                prompt_path,
                api_key.as_deref(),
                &request.shots,
                &mut output,
            )
            .await
        }
    };
    let event = match result {
        Ok(()) if output.bytes == 0 => {
            InferenceEvent::Failed(Error::new("The model returned no text"))
        }
        Ok(()) => InferenceEvent::Finished {
            tokens: output.tokens,
            elapsed: started.elapsed(),
        },
        Err(error) => InferenceEvent::Failed(error),
    };
    (request.emit)(event);
}

async fn live_stream(
    client: &Client,
    endpoint: &Url,
    model: &str,
    prompt_path: &Path,
    stored_key: Option<&str>,
    shots: &[Arc<[u8]>],
    output: &mut Output<'_>,
) -> Result<()> {
    let key = api_key(endpoint, stored_key)?;
    let prompt = match std::fs::read_to_string(prompt_path) {
        Ok(prompt) if prompt.trim().is_empty() => {
            return Err(Error::new("system_prompt.txt is empty"))
        }
        Ok(prompt) => prompt,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => DEFAULT_PROMPT.to_owned(),
        Err(error) => {
            return Err(Error::new(format!(
                "Could not read system_prompt.txt. {error}"
            )))
        }
    };
    let mut content: Vec<_> = shots
        .iter()
        .map(|shot| {
            let mut url = String::from("data:image/jpeg;base64,");
            STANDARD.encode_string(shot, &mut url);
            json!({"type": "image_url", "image_url": {"url": url, "detail": "high"}})
        })
        .collect();
    content.push(json!({"type": "text", "text": USER_TEMPLATE_PROMPT}));
    let body = json!({
        "model": model, "temperature": 0.1, "stream": true, "stream_options": {"include_usage": true},
        "messages": [{"role": "system", "content": prompt}, {"role": "user", "content": content}]
    });
    let mut request = client.post(endpoint.clone()).json(&body);
    if let Some(key) = key {
        request = request.bearer_auth(key);
    }
    let mut response = request.send().await.map_err(request_error)?;
    if !response.status().is_success() {
        return Err(Error::new(format!(
            "Inference endpoint returned HTTP {}",
            response.status().as_u16()
        )));
    }
    let mut sse = Sse::default();
    while let Some(chunk) = response.chunk().await.map_err(request_error)? {
        if sse.feed(&chunk, |event| output.event(event))? {
            return Ok(());
        }
    }
    if output.finished {
        Ok(())
    } else {
        Err(Error::new("Inference stream ended before completion"))
    }
}

fn request_error(error: reqwest::Error) -> Error {
    let message = if error.is_timeout() {
        "Inference timed out after 30 seconds"
    } else if error.is_connect() {
        "Could not connect to the inference endpoint"
    } else {
        "Inference connection failed"
    };
    Error::new(message)
}

fn endpoint(base: &str) -> Result<Url> {
    let mut url =
        Url::parse(base).map_err(|_| Error::new("apiBaseUrl must be an HTTP or HTTPS URL"))?;
    if url.host().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return Err(Error::new(
            "apiBaseUrl must have a host and contain no credentials, query or fragment",
        ));
    }
    if url.scheme() != "https" && !(url.scheme() == "http" && loopback(&url)) {
        return Err(Error::new(
            "Use HTTPS for remote inference endpoints. HTTP is supported on loopback.",
        ));
    }
    let path = url.path().trim_end_matches('/');
    let path = if path.ends_with("/chat/completions") {
        path.to_owned()
    } else if path.ends_with("/v1") || path.ends_with("/openai") {
        format!("{path}/chat/completions")
    } else {
        format!("{path}/v1/chat/completions")
    };
    url.set_path(&path);
    Ok(url)
}

fn loopback(url: &Url) -> bool {
    url.host_str().is_some_and(|host| {
        host == "localhost"
            || host
                .trim_matches(['[', ']'])
                .parse::<IpAddr>()
                .is_ok_and(|ip| ip.is_loopback())
    })
}

fn api_key(endpoint: &Url, stored_key: Option<&str>) -> Result<Option<String>> {
    let key = crate::config::env_api_key().or_else(|| stored_key.map(str::to_owned));
    if key.is_none() && !loopback(endpoint) {
        return Err(Error::new(
            "Set FINALSIGHT_API_KEY or paste a key in Settings, or enable mock mode",
        ));
    }
    Ok(key)
}

async fn mock_stream(output: &mut Output<'_>) -> Result<()> {
    let mut sse = Sse::default();
    for text in [
        "Read each number and add it to a running sum.\n",
        "Time O(n), space O(1).\n",
        "```cpp\n#include <iostream>\nint main() {\n  long long x, sum = 0;\n",
        "  while (std::cin >> x) sum += x;\n  std::cout << sum << '\\n';\n}\n```\n",
    ] {
        let chunk = format!(
            "data: {}\n\n",
            json!({"choices": [{"delta": {"content": text}}]})
        );
        sse.feed(chunk.as_bytes(), |event| output.event(event))?;
        tokio::task::yield_now().await;
    }
    sse.feed(b"data: [DONE]\n\n", |event| output.event(event))?;
    Ok(())
}

#[derive(Default)]
struct Sse {
    line: Vec<u8>,
    data: Vec<u8>,
}

impl Sse {
    fn feed(&mut self, bytes: &[u8], mut event: impl FnMut(&[u8]) -> Result<bool>) -> Result<bool> {
        for part in bytes.split_inclusive(|&byte| byte == b'\n') {
            if self.line.len() + self.data.len() + part.len() > MAX_EVENT {
                return Err(Error::new("Inference event exceeded 1 MiB"));
            }
            self.line.extend_from_slice(part);
            if !part.ends_with(b"\n") {
                continue;
            }
            let line = &self.line[..self.line.len() - 1];
            let line = line.strip_suffix(b"\r").unwrap_or(line);
            if line.is_empty() && !self.data.is_empty() {
                self.data.pop();
                if !self.data.is_empty() && event(&self.data)? {
                    return Ok(true);
                }
                self.data.clear();
            } else if let Some(data) = line.strip_prefix(b"data:") {
                self.data
                    .extend_from_slice(data.strip_prefix(b" ").unwrap_or(data));
                self.data.push(b'\n');
            }
            self.line.clear();
        }
        Ok(false)
    }
}

#[derive(Deserialize)]
struct Frame {
    #[serde(default)]
    choices: Vec<Choice>,
    usage: Option<Usage>,
    error: Option<serde_json::Value>,
}

#[derive(Deserialize)]
struct Choice {
    delta: Option<Delta>,
    finish_reason: Option<String>,
}

#[derive(Deserialize)]
struct Delta {
    content: Option<String>,
}

#[derive(Deserialize)]
struct Usage {
    total_tokens: Option<u64>,
}

struct Output<'a> {
    emit: &'a dyn Fn(InferenceEvent),
    bytes: usize,
    tokens: Option<u64>,
    finished: bool,
}

impl<'a> Output<'a> {
    fn new(emit: &'a dyn Fn(InferenceEvent)) -> Self {
        Self {
            emit,
            bytes: 0,
            tokens: None,
            finished: false,
        }
    }

    fn event(&mut self, data: &[u8]) -> Result<bool> {
        if data == b"[DONE]" {
            return Ok(true);
        }
        let frame: Frame = serde_json::from_slice(data)
            .map_err(|_| Error::new("Malformed inference stream event"))?;
        if frame.error.is_some() {
            return Err(Error::new("Inference provider failed during streaming"));
        }
        if let Some(tokens) = frame.usage.and_then(|usage| usage.total_tokens) {
            self.tokens = Some(tokens);
        }
        if let Some(choice) = frame.choices.into_iter().next() {
            self.finished |= choice.finish_reason.is_some();
            if let Some(content) = choice
                .delta
                .and_then(|delta| delta.content)
                .filter(|text| !text.is_empty())
            {
                self.bytes += content.len();
                if self.bytes > MAX_OUTPUT {
                    return Err(Error::new("Inference output exceeded 128 KiB"));
                }
                (self.emit)(InferenceEvent::Delta(content));
            }
        }
        Ok(false)
    }
}

/// Return the contents of the last complete fenced block, with line endings intact.
pub fn last_code_block(source: &str) -> Option<&str> {
    let mut offset = 0;
    let mut open = None;
    let mut last = None;
    for line in source.split_inclusive('\n') {
        let trimmed = line.trim();
        let ticks = trimmed.bytes().take_while(|&byte| byte == b'`').count();
        if let Some((start, fence)) = open {
            if ticks >= fence && ticks == trimmed.len() {
                last = Some(&source[start..offset]);
                open = None;
            }
        } else if ticks >= 3 {
            open = Some((offset + line.len(), ticks));
        }
        offset += line.len();
    }
    last
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::{self, Receiver};

    fn start(inference: &Inference, shots: Vec<Arc<[u8]>>) -> Receiver<InferenceEvent> {
        let (send, receive) = mpsc::channel();
        inference
            .start(shots, move |event| {
                let _ = send.send(event);
            })
            .expect("start inference");
        receive
    }

    fn collect(receive: Receiver<InferenceEvent>) -> (String, Option<u64>) {
        let mut text = String::new();
        loop {
            match receive
                .recv_timeout(Duration::from_secs(5))
                .expect("stream update")
            {
                InferenceEvent::Delta(chunk) => text.push_str(&chunk),
                InferenceEvent::Finished { tokens, .. } => return (text, tokens),
                InferenceEvent::Failed(error) => panic!("{error}"),
            }
        }
    }

    #[test]
    fn mock_streams_copyable_code_without_using_the_endpoint() {
        let config = serde_json::from_value(json!({"mock": true, "apiBaseUrl": "unused"}))
            .expect("mock config");
        let inference = Inference::new(&config, PathBuf::from("unused")).expect("mock worker");
        let mut buffer = crate::ShotBuffer::new(10).expect("create buffer");
        buffer.append(vec![1, 2, 3], Instant::now());
        let ready = buffer
            .take_due(buffer.deadline().expect("debounce deadline"))
            .expect("debounced shots");
        let (text, tokens) = collect(start(&inference, ready));
        assert!(text.starts_with("Read each number"));
        assert!(last_code_block(&text)
            .expect("fenced code")
            .starts_with("#include"));
        assert_eq!(tokens, None);
    }

    #[test]
    fn sse_handles_fragmented_utf8_and_multiline_events() {
        let mut decoder = Sse::default();
        let mut events = Vec::new();
        for byte in
            ": comment\r\ndata: {\r\ndata: \"name\":\"café\"}\r\n\r\ndata: [DONE]\n\n".bytes()
        {
            decoder
                .feed(&[byte], |data| {
                    events.push(data.to_vec());
                    Ok(false)
                })
                .expect("parse SSE");
        }
        assert_eq!(events, ["{\n\"name\":\"café\"}".as_bytes(), b"[DONE]"]);
        assert_eq!(
            last_code_block("```\nold\n```\n```cpp\nnew\n```\n```cpp\nincomplete"),
            Some("new\n")
        );
    }

    #[test]
    fn endpoint_rejects_insecure_remote_hosts_and_preserves_v1_prefix() {
        assert!(endpoint("http://example.com").is_err());
        assert!(endpoint("https://name:password@example.com").is_err());
        assert_eq!(
            endpoint("http://[::1]:1234/local/v1/")
                .expect("local endpoint")
                .path(),
            "/local/v1/chat/completions"
        );
        assert_eq!(
            endpoint("https://generativelanguage.googleapis.com/v1beta/openai/")
                .expect("gemini openai base")
                .path(),
            "/v1beta/openai/chat/completions"
        );
        assert_eq!(
            endpoint("https://generativelanguage.googleapis.com/v1beta/openai/chat/completions")
                .expect("gemini full endpoint")
                .path(),
            "/v1beta/openai/chat/completions"
        );
    }

    #[test]
    #[ignore = "requires the local Bun SSE fixture"]
    fn live_sse_replaces_the_active_request() {
        let config = serde_json::from_value(json!({
            "apiBaseUrl": std::env::var("FINALSIGHT_TEST_ENDPOINT").expect("fixture URL"),
            "model": "fixture-model"
        }))
        .expect("live config");
        let prompt =
            PathBuf::from(std::env::var_os("FINALSIGHT_TEST_PROMPT").expect("fixture prompt"));
        let inference = Inference::new(&config, prompt).expect("live worker");
        let shots = vec![Arc::from(&[1, 2, 3][..])];
        let first = start(&inference, shots.clone());
        assert!(
            matches!(first.recv_timeout(Duration::from_secs(5)), Ok(InferenceEvent::Delta(text)) if text == "first")
        );
        let (text, tokens) = collect(start(&inference, shots));
        assert_eq!(text, "replacement\n```cpp\nint main() {}\n```\n");
        assert_eq!(tokens, Some(42));
        assert!(matches!(
            first.recv_timeout(Duration::from_secs(5)),
            Err(mpsc::RecvTimeoutError::Disconnected)
        ));
    }
}

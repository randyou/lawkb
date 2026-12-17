use std::time::Duration;

use async_trait::async_trait;
use futures_util::StreamExt;
use reqwest::{Client, StatusCode, redirect::Policy};
use serde::{Deserialize, Serialize};
use thiserror::Error;
use tokio::sync::mpsc;

use crate::{ChatBackend, ModelProfile, ProfileError, SseDecoder, SseError};

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct ChatRequest {
    pub messages: Vec<ChatMessage>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct ChatMessage {
    pub role: ChatRole,
    pub content: String,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ChatRole {
    System,
    User,
    Assistant,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub enum StreamEvent {
    Started {
        model: String,
    },
    Delta(String),
    Completed {
        finish_reason: Option<String>,
        usage: Option<Usage>,
    },
    Failed(String),
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct Usage {
    pub input_tokens: Option<u64>,
    pub output_tokens: Option<u64>,
}

#[derive(Clone, Debug)]
pub struct ChatCompletionClient {
    profile: ModelProfile,
    client: Client,
}

impl ChatCompletionClient {
    pub fn new(profile: ModelProfile) -> Result<Self, LlmError> {
        let client = Client::builder()
            .redirect(Policy::none())
            .timeout(Duration::from_secs(profile.timeout_seconds()))
            .build()?;
        Ok(Self { profile, client })
    }

    #[must_use]
    pub fn profile(&self) -> &ModelProfile {
        &self.profile
    }
}

#[derive(Serialize)]
struct WireRequest<'a> {
    model: &'a str,
    messages: &'a [ChatMessage],
    stream: bool,
}

#[derive(Deserialize)]
struct WireChunk {
    #[serde(default)]
    choices: Vec<WireChoice>,
    usage: Option<WireUsage>,
    error: Option<WireError>,
}

#[derive(Deserialize)]
struct WireChoice {
    delta: WireDelta,
    finish_reason: Option<String>,
}

#[derive(Deserialize, Default)]
struct WireDelta {
    content: Option<String>,
}

#[derive(Deserialize)]
struct WireUsage {
    prompt_tokens: Option<u64>,
    completion_tokens: Option<u64>,
}

#[derive(Deserialize)]
struct WireError {
    message: Option<String>,
}

#[async_trait]
impl ChatBackend for ChatCompletionClient {
    fn profile(&self) -> &ModelProfile {
        &self.profile
    }

    async fn stream(
        &self,
        request: ChatRequest,
        events: mpsc::UnboundedSender<StreamEvent>,
    ) -> Result<(), LlmError> {
        if request.messages.is_empty() {
            return Err(LlmError::EmptyMessages);
        }
        let endpoint = self.profile.endpoint().map_err(LlmError::Profile)?;
        let mut builder = self
            .client
            .post(endpoint)
            .header("accept", "text/event-stream")
            .json(&WireRequest {
                model: self.profile.model(),
                messages: &request.messages,
                stream: true,
            });
        if let Some(key) = self.profile.api_key() {
            builder = builder.bearer_auth(key);
        }
        let response = builder.send().await?;
        if response.status().is_redirection() {
            return Err(LlmError::RedirectRefused);
        }
        if !response.status().is_success() {
            return Err(LlmError::HttpStatus(response.status()));
        }
        let _ = events.send(StreamEvent::Started {
            model: self.profile.model().to_owned(),
        });

        let mut decoder = SseDecoder::new();
        let mut body = response.bytes_stream();
        let mut finish_reason = None;
        let mut usage = None;
        let mut done = false;
        while let Some(chunk) = body.next().await {
            let chunk = chunk?;
            for event in decoder.push(&chunk)? {
                process_event(
                    event.data.as_str(),
                    &events,
                    &mut finish_reason,
                    &mut usage,
                    &mut done,
                )?;
            }
            if done {
                break;
            }
        }
        if !done && let Some(event) = decoder.finish()? {
            process_event(
                event.data.as_str(),
                &events,
                &mut finish_reason,
                &mut usage,
                &mut done,
            )?;
        }
        if !done {
            return Err(LlmError::UnexpectedEof);
        }
        let _ = events.send(StreamEvent::Completed {
            finish_reason,
            usage,
        });
        Ok(())
    }
}

fn process_event(
    data: &str,
    events: &mpsc::UnboundedSender<StreamEvent>,
    finish_reason: &mut Option<String>,
    usage: &mut Option<Usage>,
    done: &mut bool,
) -> Result<(), LlmError> {
    if data.trim() == "[DONE]" {
        *done = true;
        return Ok(());
    }
    let chunk: WireChunk = serde_json::from_str(data).map_err(LlmError::MalformedEvent)?;
    if let Some(error) = chunk.error {
        return Err(LlmError::Provider(
            error
                .message
                .unwrap_or_else(|| "provider reported an error".into()),
        ));
    }
    for choice in chunk.choices {
        if let Some(content) = choice.delta.content.filter(|value| !value.is_empty()) {
            let _ = events.send(StreamEvent::Delta(content));
        }
        if choice.finish_reason.is_some() {
            *finish_reason = choice.finish_reason;
        }
    }
    if let Some(wire_usage) = chunk.usage {
        *usage = Some(Usage {
            input_tokens: wire_usage.prompt_tokens,
            output_tokens: wire_usage.completion_tokens,
        });
    }
    Ok(())
}

#[derive(Debug, Error)]
pub enum LlmError {
    #[error("profile is invalid: {0}")]
    Profile(ProfileError),
    #[error("messages must not be empty")]
    EmptyMessages,
    #[error("HTTP request failed: {0}")]
    Http(#[from] reqwest::Error),
    #[error("HTTP redirect was refused")]
    RedirectRefused,
    #[error("model endpoint returned HTTP status {0}")]
    HttpStatus(StatusCode),
    #[error("provider error: {0}")]
    Provider(String),
    #[error("SSE decoder failed: {0}")]
    Sse(#[from] SseError),
    #[error("malformed OpenAI-compatible stream event: {0}")]
    MalformedEvent(serde_json::Error),
    #[error("stream ended before the [DONE] marker")]
    UnexpectedEof,
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    async fn read_request(socket: &mut tokio::net::TcpStream) -> String {
        let mut buffer = Vec::new();
        let mut chunk = [0_u8; 4096];
        let header_end;
        loop {
            let read = socket.read(&mut chunk).await.unwrap();
            assert!(read > 0);
            buffer.extend_from_slice(&chunk[..read]);
            if let Some(position) = buffer.windows(4).position(|part| part == b"\r\n\r\n") {
                header_end = position + 4;
                break;
            }
        }
        let headers = String::from_utf8_lossy(&buffer[..header_end]).to_ascii_lowercase();
        let content_length = headers
            .lines()
            .find_map(|line| line.strip_prefix("content-length:"))
            .and_then(|value| value.trim().parse::<usize>().ok())
            .unwrap_or(0);
        let expected = header_end + content_length;
        while buffer.len() < expected {
            let read = socket.read(&mut chunk).await.unwrap();
            assert!(read > 0);
            buffer.extend_from_slice(&chunk[..read]);
        }
        String::from_utf8(buffer).unwrap()
    }

    async fn spawn_server(response: impl FnOnce() -> Vec<u8> + Send + 'static) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let request = read_request(&mut socket).await;
            let lower = request.to_ascii_lowercase();
            assert!(lower.contains("post /v1/chat/completions http/1.1"));
            assert!(lower.contains("authorization: bearer secret-test-key"));
            assert!(request.contains("\"model\":\"test-model\""));
            assert!(request.contains("\"stream\":true"));
            assert!(request.contains("劳动合同"));
            socket.write_all(&response()).await.unwrap();
            socket.shutdown().await.unwrap();
        });
        format!("http://{address}/v1/")
    }

    fn http_response(status: &str, content_type: &str, body: &[u8]) -> Vec<u8> {
        let header = format!(
            "HTTP/1.1 {status}\r\ncontent-type: {content_type}\r\ncontent-length: {}\r\nconnection: close\r\n\r\n",
            body.len()
        );
        [header.into_bytes(), body.to_vec()].concat()
    }

    #[tokio::test]
    async fn compatible_stream_normalizes_deltas_usage_and_completion() {
        let body = concat!(
            "data: {\"choices\":[{\"delta\":{\"content\":\"劳动\"},\"finish_reason\":null}]}\n\n",
            "data: {\"choices\":[{\"delta\":{\"content\":\"合同\"},\"finish_reason\":null}]}\n\n",
            "data: {\"choices\":[{\"delta\":{},\"finish_reason\":\"stop\"}],\"usage\":{\"prompt_tokens\":5,\"completion_tokens\":2}}\n\n",
            "data: [DONE]\n\n"
        )
        .as_bytes()
        .to_vec();
        let base_url =
            spawn_server(move || http_response("200 OK", "text/event-stream", &body)).await;
        let profile =
            ModelProfile::new(base_url, "test-model", Some("secret-test-key".into()), 5).unwrap();
        let client = ChatCompletionClient::new(profile).unwrap();
        let (sender, mut receiver) = mpsc::unbounded_channel();
        client
            .stream(
                ChatRequest {
                    messages: vec![ChatMessage {
                        role: ChatRole::User,
                        content: "劳动合同".into(),
                    }],
                },
                sender,
            )
            .await
            .unwrap();
        let mut events = Vec::new();
        while let Some(event) = receiver.recv().await {
            events.push(event);
        }
        assert_eq!(
            events,
            vec![
                StreamEvent::Started {
                    model: "test-model".into()
                },
                StreamEvent::Delta("劳动".into()),
                StreamEvent::Delta("合同".into()),
                StreamEvent::Completed {
                    finish_reason: Some("stop".into()),
                    usage: Some(Usage {
                        input_tokens: Some(5),
                        output_tokens: Some(2)
                    })
                }
            ]
        );
    }

    #[tokio::test]
    async fn redirects_are_refused_without_forwarding_credentials() {
        let base_url = spawn_server(|| {
            b"HTTP/1.1 302 Found\r\nlocation: https://untrusted.invalid/collect\r\ncontent-length: 0\r\nconnection: close\r\n\r\n".to_vec()
        })
        .await;
        let profile =
            ModelProfile::new(base_url, "test-model", Some("secret-test-key".into()), 5).unwrap();
        let client = ChatCompletionClient::new(profile).unwrap();
        let (sender, _receiver) = mpsc::unbounded_channel();
        let error = client
            .stream(
                ChatRequest {
                    messages: vec![ChatMessage {
                        role: ChatRole::User,
                        content: "劳动合同".into(),
                    }],
                },
                sender,
            )
            .await
            .unwrap_err();
        assert!(matches!(error, LlmError::RedirectRefused));
    }
}

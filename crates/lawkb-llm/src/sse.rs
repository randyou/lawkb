use serde::{Deserialize, Serialize};
use thiserror::Error;

const MAX_EVENT_BYTES: usize = 1024 * 1024;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SseDecoder {
    buffer: Vec<u8>,
}

impl Default for SseDecoder {
    fn default() -> Self {
        Self::new()
    }
}

impl SseDecoder {
    #[must_use]
    pub const fn new() -> Self {
        Self { buffer: Vec::new() }
    }

    pub fn push(&mut self, bytes: &[u8]) -> Result<Vec<SseEvent>, SseError> {
        self.buffer.extend_from_slice(bytes);
        let mut events = Vec::new();
        while let Some((end, delimiter_len)) = find_delimiter(&self.buffer) {
            let raw: Vec<u8> = self.buffer.drain(..end + delimiter_len).collect();
            let content = &raw[..end];
            if let Some(event) = parse_event(content)? {
                events.push(event);
            }
            if self.buffer.len() > MAX_EVENT_BYTES {
                return Err(SseError::EventTooLarge);
            }
        }
        if self.buffer.len() > MAX_EVENT_BYTES {
            return Err(SseError::EventTooLarge);
        }
        Ok(events)
    }

    pub fn finish(&mut self) -> Result<Option<SseEvent>, SseError> {
        if self.buffer.is_empty() {
            return Ok(None);
        }
        let content = std::mem::take(&mut self.buffer);
        parse_event(&content)
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct SseEvent {
    pub event: Option<String>,
    pub data: String,
    pub id: Option<String>,
}

fn find_delimiter(buffer: &[u8]) -> Option<(usize, usize)> {
    let mut index = 0;
    while index < buffer.len() {
        if buffer[index..].starts_with(b"\r\n\r\n") {
            return Some((index, 4));
        }
        if buffer[index..].starts_with(b"\n\n") {
            return Some((index, 2));
        }
        index += 1;
    }
    None
}

fn parse_event(raw: &[u8]) -> Result<Option<SseEvent>, SseError> {
    let text = std::str::from_utf8(raw).map_err(|_| SseError::InvalidUtf8)?;
    let mut event = None;
    let mut data_lines = Vec::new();
    let mut id = None;
    for line in text.lines() {
        if line.is_empty() || line.starts_with(':') {
            continue;
        }
        let (field, value) = line.split_once(':').unwrap_or((line, ""));
        let value = value.strip_prefix(' ').unwrap_or(value);
        match field {
            "event" => event = Some(value.to_owned()),
            "data" => data_lines.push(value),
            "id" => id = Some(value.to_owned()),
            _ => {}
        }
    }
    if data_lines.is_empty() {
        return Ok(None);
    }
    Ok(Some(SseEvent {
        event,
        data: data_lines.join("\n"),
        id,
    }))
}

#[derive(Clone, Debug, Error, Eq, PartialEq)]
pub enum SseError {
    #[error("SSE event contains invalid UTF-8")]
    InvalidUtf8,
    #[error("SSE event exceeds the configured limit")]
    EventTooLarge,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decoder_handles_fragmented_crlf_multiline_data_and_chinese_utf8() {
        let mut decoder = SseDecoder::new();
        let body = "event: message\r\nid: 7\r\ndata: 你\r\ndata: 好\r\n\r\ndata: done\n\n";
        let bytes = body.as_bytes();
        let split = body.find('你').unwrap() + 1;
        assert_eq!(decoder.push(&bytes[..split]).unwrap().len(), 0);
        let events = decoder.push(&bytes[split..]).unwrap();
        assert_eq!(
            events,
            vec![
                SseEvent {
                    event: Some("message".into()),
                    data: "你\n好".into(),
                    id: Some("7".into()),
                },
                SseEvent {
                    event: None,
                    data: "done".into(),
                    id: None,
                },
            ]
        );
    }

    #[test]
    fn comments_and_trailing_event_are_supported() {
        let mut decoder = SseDecoder::new();
        decoder.push(b": keepalive\n\n").unwrap();
        decoder.push(b"data: tail").unwrap();
        assert_eq!(decoder.finish().unwrap().unwrap().data, "tail");
    }
}

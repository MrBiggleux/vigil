//! Minimal Server-Sent Events parser. All three cloud APIs (and Ollama /
//! LM Studio in OpenAI mode) stream their answers this way.

#[derive(Debug, PartialEq, Eq)]
pub struct SseEvent {
    pub event: Option<String>,
    pub data: String,
}

#[derive(Default)]
pub struct SseParser {
    buf: Vec<u8>,
}

impl SseParser {
    /// Feeds raw bytes (chunks may split lines or UTF-8 characters) and
    /// returns every event completed so far.
    pub fn push(&mut self, chunk: &[u8]) -> Vec<SseEvent> {
        self.buf
            .extend(chunk.iter().copied().filter(|b| *b != b'\r'));
        let mut events = Vec::new();
        while let Some(end) = self.buf.windows(2).position(|w| w == b"\n\n") {
            let block: Vec<u8> = self.buf.drain(..end + 2).collect();
            if let Some(event) = parse_block(&String::from_utf8_lossy(&block)) {
                events.push(event);
            }
        }
        events
    }
}

fn parse_block(block: &str) -> Option<SseEvent> {
    let mut event = None;
    let mut data = Vec::new();
    for line in block.lines() {
        if let Some(v) = line.strip_prefix("event:") {
            event = Some(v.trim().to_owned());
        } else if let Some(v) = line.strip_prefix("data:") {
            data.push(v.strip_prefix(' ').unwrap_or(v).to_owned());
        }
    }
    if data.is_empty() {
        None
    } else {
        Some(SseEvent {
            event,
            data: data.join("\n"),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_events_split_across_chunks() {
        let mut p = SseParser::default();
        assert!(p
            .push(b"event: content_block_delta\r\ndata: {\"a\":")
            .is_empty());
        let events = p.push(b"1}\r\n\r\ndata: [DONE]\n\n: keep-alive\n\n");
        assert_eq!(
            events,
            vec![
                SseEvent {
                    event: Some("content_block_delta".into()),
                    data: "{\"a\":1}".into()
                },
                SseEvent {
                    event: None,
                    data: "[DONE]".into()
                },
            ]
        );
    }

    #[test]
    fn keeps_multibyte_characters_intact() {
        let mut p = SseParser::default();
        let text = "data: café\n\n".as_bytes();
        let (a, b) = text.split_at(9); // splits inside "é"
        assert!(p.push(a).is_empty());
        assert_eq!(p.push(b)[0].data, "café");
    }
}

//! An SSE event can straddle any number of HTTP chunks, even halfway
//! through a Unicode scalar. Decode only after a complete blank line.

const MAX_EVENT_BYTES: usize = 8 * 1024 * 1024;

#[derive(Default)]
pub(crate) struct EventStream {
    line: Vec<u8>,
    data: Vec<u8>,
    after_cr: bool,
}

impl EventStream {
    pub(crate) fn push(&mut self, byte: u8) -> Result<Option<Vec<u8>>, String> {
        let crlf = self.after_cr && byte == b'\n';
        self.after_cr = byte == b'\r';
        if crlf {
            return Ok(None);
        }
        if !matches!(byte, b'\r' | b'\n') {
            if self.line.len() + self.data.len() >= MAX_EVENT_BYTES {
                return Err("The provider sent an oversized event.".into());
            }
            self.line.push(byte);
            return Ok(None);
        }
        if self.line.is_empty() {
            return Ok((!self.data.is_empty()).then(|| std::mem::take(&mut self.data)));
        }

        // Only data fields are portable. Ignore comments, retry hints,
        // IDs and named events: these providers include types in the JSON.
        let line = self
            .line
            .strip_prefix(b"\xef\xbb\xbf")
            .unwrap_or(&self.line);
        if let Some(data) = line.strip_prefix(b"data:") {
            if !self.data.is_empty() {
                self.data.push(b'\n');
            }
            self.data
                .extend_from_slice(data.strip_prefix(b" ").unwrap_or(data));
        }
        self.line.clear();
        Ok(None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_mixed_line_endings_utf8_comments_and_multiline_events() {
        let wire = ": ping\r\n\r\nevent: test\nid: 42\ndata:{\r\ndata: \"test\":\"🍎\"}\r\n\r\ndata: [DONE]\r\r";
        let mut stream = EventStream::default();
        let events: Vec<_> = wire
            .bytes()
            .filter_map(|b| stream.push(b).unwrap())
            .collect();
        assert_eq!(events, ["{\n\"test\":\"🍎\"}".as_bytes(), b"[DONE]"]);
    }

    #[test]
    fn bounds_memory_even_without_line_breaks() {
        let mut stream = EventStream {
            line: vec![b' '; MAX_EVENT_BYTES],
            ..Default::default()
        };
        assert!(stream.push(b' ').is_err());
    }
}

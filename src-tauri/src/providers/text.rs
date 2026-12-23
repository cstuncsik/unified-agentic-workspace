//! Most servers send reasoning in a distinct field, which we never read.
//! Some compatible servers instead prefix content with a <think> block.

const OPEN: &str = "<think>";
const CLOSE: &str = "</think>";
const MAX_REPLY_BYTES: usize = 4 * 1024 * 1024;

enum Phase {
    Prefix,
    Thinking,
    Answer,
}

pub(super) struct PublicText<'a> {
    key: Option<&'a str>,
    phase: Phase,
    pending: String,
    bytes: usize,
}

impl<'a> PublicText<'a> {
    pub fn new(key: Option<&'a str>, compatible: bool) -> Self {
        Self {
            key: key.filter(|s| !s.is_empty()),
            phase: if compatible {
                Phase::Prefix
            } else {
                Phase::Answer
            },
            pending: String::new(),
            bytes: 0,
        }
    }

    pub fn push(&mut self, text: &str) -> Result<String, String> {
        self.pending.push_str(text);
        if matches!(self.phase, Phase::Prefix) {
            if self.pending.len() > MAX_REPLY_BYTES {
                return Err("The reply exceeded the 4 MiB limit.".into());
            }
            let prefix = self.pending.trim_start();
            if prefix.len() < OPEN.len() && OPEN.starts_with(prefix) {
                return Ok(String::new());
            }
            self.phase = if prefix.starts_with(OPEN) {
                Phase::Thinking
            } else {
                Phase::Answer
            };
        }
        if matches!(self.phase, Phase::Thinking) {
            let Some((_, answer)) = self.pending.split_once(CLOSE) else {
                self.pending = keep_prefix(&self.pending, CLOSE).to_owned();
                return Ok(String::new());
            };
            self.pending = answer.to_owned();
            self.phase = Phase::Answer;
        }
        // A server may echo credentials, even across events. Never emit
        // their prefix until the next event rules out a full match.
        let mut ready = std::mem::take(&mut self.pending);
        if let Some(key) = self.key {
            if ready.contains(key) {
                return Err(
                    "The provider returned your API key. Check the endpoint and rotate the key."
                        .into(),
                );
            }
            self.pending = ready.split_off(ready.len() - keep_prefix(&ready, key).len());
        }
        self.bytes += ready.len();
        if self.bytes + self.pending.len() > MAX_REPLY_BYTES {
            return Err("The reply exceeded the 4 MiB limit.".into());
        }
        Ok(ready)
    }

    pub fn finish(self, has_calls: bool) -> Result<String, String> {
        if matches!(self.phase, Phase::Thinking)
            || (!has_calls && self.bytes == 0 && self.pending.trim().is_empty())
        {
            return Err(
                "The model returned no visible text. Check the model and reasoning settings."
                    .into(),
            );
        }
        Ok(self.pending)
    }
}

// Only retain a suffix that could become a match when more text arrives.
fn keep_prefix<'a>(text: &'a str, pattern: &str) -> &'a str {
    let len = (1..pattern.len().min(text.len() + 1))
        .rev()
        .find(|&n| text.as_bytes().ends_with(&pattern.as_bytes()[..n]))
        .unwrap_or(0);
    &text[text.len() - len..]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reasoning_tags_and_key_echoes_can_span_events() {
        let mut text = PublicText::new(Some("secret-key"), true);
        for hidden in ["  <th", "ink>🤔", "private", "</th"] {
            assert_eq!(text.push(hidden).unwrap(), "");
        }
        assert_eq!(text.push("ink>Hello sec").unwrap(), "Hello ");
        assert_eq!(text.push("tion").unwrap(), "section");
        assert_eq!(text.push(" secret-").unwrap(), " ");
        assert!(text.push("key").is_err());
    }

    #[test]
    fn preserves_partial_matches_at_normal_completion() {
        let mut text = PublicText::new(Some("secret-key"), false);
        assert_eq!(text.push("first sec").unwrap(), "first ");
        assert_eq!(text.finish(false).unwrap(), "sec");
    }
}

use crate::accounts::{Account, Provider};

pub(super) const OUTPUT_LIMIT: u64 = 16_384;

/// Reserve the entire input context plus the explicit output limit at
/// Standard rates. Never apply these assumptions to a proxy or custom model.
/// https://developers.openai.com/api/docs/models/gpt-4o-mini
pub fn max_cost_micros(account: &Account, model: &str) -> Option<u64> {
    if account.provider != Provider::OpenAi
        || account.endpoint != "https://api.openai.com/v1"
        || model != "gpt-4o-mini"
    {
        return None;
    }
    // Hundredths of a US dollar per million tokens, rounded up once.
    Some((128_000 * 15 + OUTPUT_LIMIT * 60).div_ceil(100))
}

const BASIC: &[&str] = &["low", "medium", "high"];
const EXTENDED: &[&str] = &["low", "medium", "high", "xhigh", "max"];
const OPTIONAL: &[&str] = &["none", "low", "medium", "high", "xhigh"];
const FULL: &[&str] = &["none", "low", "medium", "high", "xhigh", "max"];

// Standard short-context USD per million input and output tokens. No
// assumptions about discounts, regional rates or cache hits. Keep exact
// provider/model matches: compatible servers control their own billing.
// https://platform.claude.com/docs/en/about-claude/pricing
// https://platform.claude.com/docs/en/build-with-claude/effort
// https://developers.openai.com/api/docs/pricing
// https://developers.openai.com/api/docs/models
fn metadata(provider: Provider, id: &str) -> Option<(f64, f64, &'static [&'static str])> {
    use Provider::{Anthropic, OpenAi};
    Some(match (provider, id) {
        (Anthropic, "claude-fable-5-2" | "claude-mythos-5-2") => (8., 40., EXTENDED),
        (Anthropic, "claude-opus-5-6" | "claude-opus-5-5") => (4., 20., EXTENDED),
        (Anthropic, "claude-opus-5" | "claude-opus-4-8" | "claude-opus-4-7") => (5., 25., EXTENDED),
        (Anthropic, "claude-sonnet-5-6" | "claude-sonnet-5-5" | "claude-sonnet-5") => {
            (2., 10., EXTENDED)
        }
        (Anthropic, "claude-haiku-5-5") => (0.10, 0.50, EXTENDED),
        (Anthropic, "claude-opus-4-6") => (5., 25., &["low", "medium", "high", "max"]),
        (Anthropic, "claude-sonnet-4-6") => (3., 15., &["low", "medium", "high", "max"]),
        (Anthropic, "claude-opus-4-5" | "claude-opus-4-5-20251101") => (5., 25., BASIC),
        (
            Anthropic,
            "claude-sonnet-4-5" | "claude-sonnet-4-5-20250929" | "claude-sonnet-4-20250514",
        ) => (3., 15., &[]),
        (Anthropic, "claude-haiku-4-5" | "claude-haiku-4-5-20251001") => (1., 5., &[]),
        (OpenAi, "gpt-6.3-astra" | "gpt-6.2-astra") => (8., 40., EXTENDED),
        (OpenAi, "gpt-6.2-sol") => (2., 10., EXTENDED),
        (OpenAi, "gpt-6.1-terra") => (1., 5., FULL),
        (OpenAi, "gpt-6-luna") => (0.10, 0.50, FULL),
        (OpenAi, "gpt-5.6" | "gpt-5.6-sol") => (5., 30., FULL),
        (OpenAi, "gpt-5.5") => (5., 30., OPTIONAL),
        (OpenAi, "gpt-5.4") => (2.50, 15., OPTIONAL),
        (OpenAi, "gpt-5.4-mini") => (0.75, 4.50, OPTIONAL),
        (OpenAi, "gpt-5.4-nano") => (0.20, 1.25, OPTIONAL),
        (OpenAi, "gpt-5.2") => (1.75, 14., OPTIONAL),
        (OpenAi, "gpt-5.1") => (1.25, 10., &["none", "low", "medium", "high"]),
        (OpenAi, "gpt-5") => (1.25, 10., &["minimal", "low", "medium", "high"]),
        (OpenAi, "gpt-5-mini") => (0.25, 2., BASIC),
        (OpenAi, "gpt-5-nano") => (0.05, 0.40, BASIC),
        (OpenAi, "o3") => (2., 8., BASIC),
        (OpenAi, "o4-mini") => (1.10, 4.40, BASIC),
        (OpenAi, "gpt-4.1") => (2., 8., &[]),
        (OpenAi, "gpt-4.1-mini") => (0.40, 1.60, &[]),
        (OpenAi, "gpt-4.1-nano") => (0.10, 0.40, &[]),
        (OpenAi, "gpt-4o") => (2.50, 10., &[]),
        (OpenAi, "gpt-4o-mini") => (0.15, 0.60, &[]),
        _ => return None,
    })
}

pub fn pricing(provider: Provider, model: &str) -> Option<(f64, f64, &'static str)> {
    metadata(provider, model).map(|(input, output, _)| (input, output, "2026-12-22"))
}

pub fn reasoning_options(provider: Provider, model: &str) -> Vec<&'static str> {
    metadata(provider, model)
        .map(|(_, _, options)| options.to_vec())
        .unwrap_or_default()
}

// Discovery does not promise input modalities. Default unknown IDs to text
// only, including arbitrary compatible servers. Do not probe by sending data.
pub fn supports_images(provider: Provider, model: &str) -> bool {
    match provider {
        Provider::Anthropic => {
            metadata(provider, model).is_some() || model.starts_with("claude-3-")
        }
        Provider::OpenAi => metadata(provider, model).is_some(),
        _ => {
            let id = model
                .rsplit('/')
                .next()
                .unwrap_or(model)
                .split(':')
                .next()
                .unwrap_or_default();
            matches!(
                id,
                "llava"
                    | "llava-llama3"
                    | "llava-phi3"
                    | "bakllava"
                    | "llama3.2-vision"
                    | "qwen2-vl"
                    | "qwen2.5vl"
                    | "qwen3-vl"
                    | "minicpm-v"
                    | "moondream"
                    | "pixtral"
            )
        }
    }
}

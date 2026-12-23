use crate::{accounts::Provider, providers};
use serde::{Deserialize, Serialize};

/// Store the estimate with the run, so a later change in rates never reprices
/// old replies. Missing values in a total must not silently count as zero.
#[derive(Clone, Default, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Usage {
    pub input: Option<u64>,
    pub output: Option<u64>,
    pub estimated: bool,
    pub input_estimated: bool,
    pub output_estimated: bool,
    pub cost: Option<f64>,
    pub price_date: Option<String>,
}

impl Usage {
    pub fn measure(
        provider: Provider,
        model: &str,
        reported: providers::Usage,
        input_chars: usize,
        output: &str,
    ) -> Self {
        // A text-only approximation, excluding framing and hidden reasoning.
        let estimate = |n: usize| (n > 0).then(|| (n as u64).div_ceil(4));
        let input = reported.input.or_else(|| estimate(input_chars));
        let output = reported.output.or_else(|| estimate(output.chars().count()));
        let input_estimated = reported.input.is_none() && input.is_some();
        let output_estimated = reported.output.is_none() && output.is_some();
        let price = providers::pricing(provider, model);
        let cost = input
            .zip(output)
            .zip(price)
            .map(|((i, o), (a, b, _))| (i as f64 * a + o as f64 * b) / 1_000_000.);
        Self {
            input,
            output,
            estimated: input_estimated || output_estimated,
            input_estimated,
            output_estimated,
            cost,
            price_date: price.map(|(_, _, date)| date.to_owned()),
        }
    }

    pub fn combine(self, other: Self) -> Self {
        let add = |a: Option<u64>, b| a.zip(b).and_then(|(a, b)| a.checked_add(b));
        Self {
            input: add(self.input, other.input),
            output: add(self.output, other.output),
            estimated: self.estimated || other.estimated,
            input_estimated: self.input_estimated || other.input_estimated,
            output_estimated: self.output_estimated || other.output_estimated,
            cost: self.cost.zip(other.cost).map(|(a, b)| a + b),
            price_date: if self.price_date == other.price_date {
                self.price_date
            } else {
                None
            },
        }
    }
}

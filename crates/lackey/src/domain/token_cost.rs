//! What a task has cost so far, from the tokens its stream showed: each of the agent's messages
//! carries the tokens its call used, so a task the person stopped is charged what was seen,
//! not its whole cap.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// The tokens one call of the agent used, as its message reports them.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TokenUsage {
    pub input: u64,
    pub output: u64,
    /// Read from the prompt cache: a tenth of the input price.
    pub cache_read: u64,
    /// Written to the cache for five minutes: 1.25 times the input price.
    pub cache_write_5m: u64,
    /// Written to the cache for an hour: twice the input price.
    pub cache_write_1h: u64,
}

/// The usage of an assistant message's `usage` object; `None` when it has none. A cache write
/// with no split by lifetime counts as a five-minute one.
///
/// Example: `{"input_tokens": 8, "output_tokens": 141, "cache_read_input_tokens": 5024,
/// "cache_creation_input_tokens": 1896}` is 8 in, 141 out, 5,024 read, 1,896 written for 5m.
pub fn usage_of(usage: &Value) -> Option<TokenUsage> {
    let count = |key: &str| usage[key].as_u64().unwrap_or(0);
    usage.as_object()?;
    let written = count("cache_creation_input_tokens");
    let split = &usage["cache_creation"];
    let (write_5m, write_1h) = if split.is_object() {
        let five = split["ephemeral_5m_input_tokens"].as_u64().unwrap_or(0);
        let hour = split["ephemeral_1h_input_tokens"].as_u64().unwrap_or(0);
        (five, hour)
    } else {
        (written, 0)
    };
    Some(TokenUsage {
        input: count("input_tokens"),
        output: count("output_tokens"),
        cache_read: count("cache_read_input_tokens"),
        cache_write_5m: write_5m,
        cache_write_1h: write_1h,
    })
}

/// The prices a task's spend is counted at: the known prices, `[input, output]` dollars per
/// million tokens, and the dearest of them. A model with no known price is counted at the
/// dearest, so the cap may stop a task early but never late.
///
/// Example: with sonnet known at `[2.0, 10.0]` and the dearest at `[4.0, 20.0]`, a call on
/// `made-up-model-9` of 100,000 output tokens counts $2.00, not $0.
#[derive(Debug, Clone, Copy)]
pub struct Prices {
    /// A model's price by its id or an alias; `None` for a model it does not know.
    pub known: fn(&str) -> Option<[f64; 2]>,
    /// The dearest known price, computed over the same table.
    pub dearest: [f64; 2],
}

impl Prices {
    /// The price a call on `model` that used `usage` is counted at, and whether it was the
    /// model's own.
    fn counted(&self, model: &str, usage: &TokenUsage) -> ([f64; 2], Pricing) {
        match (self.known)(model) {
            Some(price) => (price, Pricing::Known),
            // A message no model call made (`<synthetic>`, claude's error text) names no model
            // with a price, and used no tokens: there is nothing to count high.
            None if *usage == TokenUsage::default() => ([0.0, 0.0], Pricing::Known),
            None => (self.dearest, Pricing::UnknownCountedHigh),
        }
    }
}

/// Whether a spend was counted at the models' own prices, or a model had no known price and its
/// calls were counted at the dearest known one (`price unknown, counted high` on the task line).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Pricing {
    #[default]
    Known,
    UnknownCountedHigh,
}

impl Pricing {
    /// The pricing of two spends added together: counted high if either was.
    pub fn and(self, other: Pricing) -> Pricing {
        match (self, other) {
            (Pricing::Known, Pricing::Known) => Pricing::Known,
            _ => Pricing::UnknownCountedHigh,
        }
    }
}

/// Dollars spent, and how they were counted.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Spend {
    pub usd: f64,
    pub pricing: Pricing,
}

/// The calls a task's stream showed, by message id: a message the stream repeats (one line per
/// block) counts once, at its last usage.
#[derive(Debug, Clone, Default)]
pub struct UsageSeen {
    calls: BTreeMap<String, (String, TokenUsage)>,
}

impl UsageSeen {
    /// One message's usage, with its model.
    pub fn saw(&mut self, message_id: &str, model: &str, usage: TokenUsage) {
        self.calls
            .insert(message_id.to_string(), (model.to_string(), usage));
    }

    /// What the calls seen cost at `prices`; `None` when none was seen. A call whose model has no
    /// known price is counted at the dearest, and the spend says so; a message that used no
    /// tokens costs nothing and says nothing.
    ///
    /// Example: one sonnet call ($2 in, $10 out) of 1,643 out, 79,554 read and 8,739 written for
    /// an hour is about $0.067, known; the same call on a model with no price, with opus ($4 in,
    /// $20 out) the dearest, is about $0.135, counted high.
    pub fn cost(&self, prices: &Prices) -> Option<Spend> {
        if self.calls.is_empty() {
            return None;
        }
        let spend = self
            .calls
            .values()
            .fold(Spend::default(), |sum, (model, usage)| {
                let ([input, output], pricing) = prices.counted(model, usage);
                Spend {
                    usd: sum.usd + dollars(usage, input, output),
                    pricing: sum.pricing.and(pricing),
                }
            });
        Some(spend)
    }
}

fn dollars(usage: &TokenUsage, input: f64, output: f64) -> f64 {
    let input_tokens = usage.input as f64
        + usage.cache_read as f64 * 0.1
        + usage.cache_write_5m as f64 * 1.25
        + usage.cache_write_1h as f64 * 2.0;
    (input_tokens * input + usage.output as f64 * output) / 1_000_000.0
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    const ONLY_SONNET_KNOWN: Prices = Prices {
        known: |model| (model == "claude-sonnet-5-5").then_some([2.0, 10.0]),
        dearest: [4.0, 20.0],
    };

    /// One call on `model` of 1,643 out, 79,554 read and 8,739 written for an hour, which the
    /// stream showed twice.
    fn one_call_on(model: &str) -> UsageSeen {
        let usage = usage_of(&json!({
            "input_tokens": 8, "output_tokens": 1643, "cache_read_input_tokens": 79554,
            "cache_creation_input_tokens": 8739,
            "cache_creation": { "ephemeral_1h_input_tokens": 8739, "ephemeral_5m_input_tokens": 0 },
        }))
        .unwrap();
        let mut seen = UsageSeen::default();
        seen.saw("msg_1", model, usage);
        seen.saw("msg_1", model, usage);
        seen
    }

    #[test]
    fn a_repeated_message_counts_once_and_cache_is_priced_by_kind() {
        let cost = one_call_on("claude-sonnet-5-5")
            .cost(&ONLY_SONNET_KNOWN)
            .unwrap();
        assert!((cost.usd - 0.0674).abs() < 0.0005, "{cost:?}");
        assert_eq!(cost.pricing, Pricing::Known);
    }

    #[test]
    fn nothing_seen_is_no_cost() {
        assert_eq!(UsageSeen::default().cost(&ONLY_SONNET_KNOWN), None);
    }

    #[test]
    fn a_model_with_no_price_is_counted_at_the_dearest() {
        let cost = one_call_on("made-up-model-9")
            .cost(&ONLY_SONNET_KNOWN)
            .unwrap();
        assert!((cost.usd - 0.1348).abs() < 0.0005, "{cost:?}");
        assert_eq!(cost.pricing, Pricing::UnknownCountedHigh);
    }

    #[test]
    fn a_message_that_used_no_tokens_is_not_counted_high() {
        let mut seen = one_call_on("claude-sonnet-5-5");
        seen.saw("msg_2", "<synthetic>", TokenUsage::default());
        seen.saw("msg_3", "", TokenUsage::default());
        let cost = seen.cost(&ONLY_SONNET_KNOWN).unwrap();
        assert!((cost.usd - 0.0674).abs() < 0.0005, "{cost:?}");
        assert_eq!(cost.pricing, Pricing::Known);
    }

    #[test]
    fn one_unknown_model_among_known_ones_counts_the_spend_high() {
        let mut seen = one_call_on("claude-sonnet-5-5");
        let one_out = TokenUsage {
            output: 1,
            ..TokenUsage::default()
        };
        seen.saw("msg_2", "made-up-model-9", one_out);
        let cost = seen.cost(&ONLY_SONNET_KNOWN).unwrap();
        assert!((cost.usd - 0.0674).abs() < 0.0005, "{cost:?}");
        assert_eq!(cost.pricing, Pricing::UnknownCountedHigh);
    }
}

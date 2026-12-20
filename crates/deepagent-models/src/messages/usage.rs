//! SDK usage snapshots projected to host counters. Missing delta fields retain values.
use crate::Usage;
use anthropic_sdk::{MessageDeltaUsage, Usage as SdkUsage};
use deepagent_core::error::{CoreError, Result};
use serde_json::{json, Value};

#[derive(Debug, Default, Clone)]
pub(super) struct UsageState {
    input: u32,
    output: u32,
    cached: Option<u32>,
    created: Option<u32>,
    creation: Option<(u32, u32)>,
    usage: Option<Usage>,
}
impl UsageState {
    pub(super) fn start(&mut self, value: SdkUsage) -> Result<Usage> {
        let creation = value
            .cache_creation
            .map(|value| -> Result<(u32, u32)> {
                Ok((
                    counter(value.ephemeral_1h_input_tokens)?,
                    counter(value.ephemeral_5m_input_tokens)?,
                ))
            })
            .transpose()?;
        self.update(
            Some(value.input_tokens),
            value.output_tokens,
            value.cache_read_input_tokens,
            value.cache_creation_input_tokens,
            creation,
        )
    }
    pub(super) fn delta(&mut self, value: MessageDeltaUsage) -> Result<Usage> {
        if self.usage.is_none() && value.input_tokens.is_none() {
            return Err(CoreError::invalid("Messages usage has no input snapshot"));
        }
        self.update(
            value.input_tokens,
            value.output_tokens,
            value.cache_read_input_tokens,
            value.cache_creation_input_tokens,
            None,
        )
    }
    fn update(
        &mut self,
        input: Option<i64>,
        output: i64,
        cached: Option<i64>,
        created: Option<i64>,
        creation: Option<(u32, u32)>,
    ) -> Result<Usage> {
        let mut next = self.clone();
        if let Some(input) = input {
            next.input = counter(input)?;
        }
        next.output = counter(output)?;
        if let Some(cached) = cached {
            next.cached = Some(counter(cached)?);
        }
        if let Some(created) = created {
            next.created = Some(counter(created)?);
        }
        if creation.is_some() {
            next.creation = creation;
        }
        let created = match (next.created, next.creation) {
            (Some(total), _) => total,
            (None, Some((hour, minute))) => checked_add(hour, minute)?,
            _ => 0,
        };
        let miss = checked_add(next.input, created)?;
        let prompt = checked_add(miss, next.cached.unwrap_or_default())?;
        let usage = Usage {
            prompt_tokens: prompt,
            completion_tokens: next.output,
            reasoning_tokens: 0,
            total_tokens: checked_add(prompt, next.output)?,
            prompt_cache_hit_tokens: next.cached.unwrap_or_default(),
            prompt_cache_miss_tokens: miss,
        };
        next.usage = Some(usage);
        *self = next;
        Ok(usage)
    }
    pub(super) fn raw(&self) -> Value {
        let mut raw = json!({"input_tokens":self.input,"output_tokens":self.output});
        if let Some(value) = self.cached {
            raw["cache_read_input_tokens"] = value.into();
        }
        if let Some(value) = self.created {
            raw["cache_creation_input_tokens"] = value.into();
        }
        if let Some((hour, minute)) = self.creation {
            raw["cache_creation"] =
                json!({"ephemeral_1h_input_tokens":hour,"ephemeral_5m_input_tokens":minute});
        }
        raw
    }
    pub(super) fn into_parts(self) -> (Option<Usage>, Option<Value>) {
        (self.usage, self.usage.map(|_| self.raw()))
    }
}
fn counter(value: i64) -> Result<u32> {
    u32::try_from(value).map_err(|_| {
        CoreError::invalid("Messages token counter must be an unsigned 32-bit integer")
    })
}
fn checked_add(left: u32, right: u32) -> Result<u32> {
    left.checked_add(right)
        .ok_or_else(|| CoreError::invalid("Messages token total exceeds the host counter range"))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn p4_split_cache_creation_is_counted_once_and_delta_totals_win() {
        let mut state = UsageState::default();
        let raw = json!({
            "input_tokens":3,"output_tokens":1,"cache_read_input_tokens":11,
            "cache_creation":{"ephemeral_1h_input_tokens":5,"ephemeral_5m_input_tokens":2}
        });
        let first = state.start(serde_json::from_value(raw).unwrap()).unwrap();
        assert_eq!(first.prompt_tokens, 21);
        assert!(state.raw().get("cache_creation_input_tokens").is_none());
        for _ in 0..2 {
            let usage = state
                .delta(
                    serde_json::from_value(
                        json!({"output_tokens":4,"cache_creation_input_tokens":7}),
                    )
                    .unwrap(),
                )
                .unwrap();
            assert_eq!(
                (
                    usage.prompt_tokens,
                    usage.total_tokens,
                    usage.prompt_cache_miss_tokens
                ),
                (21, 25, 10)
            );
        }
    }
}

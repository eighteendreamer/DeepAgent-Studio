//! One bounded admission state per physical Responses request.
use deepagent_core::error::{CoreError, Result};

#[derive(Debug, Default)]
pub(super) struct Sequence {
    last: Option<u64>,
    invalid: bool,
}

impl Sequence {
    pub(super) fn accept(&mut self, current: u64) -> Result<(u64, Option<u64>)> {
        if self.invalid {
            return Err(invalid_sequence(self.last, None));
        }
        let gap = if let Some(last) = self.last {
            if current <= last {
                self.invalid = true;
                return Err(invalid_sequence(self.last, Some(current)));
            }
            // The official contract guarantees monotonicity, not contiguity.
            // Preserve the number of unseen positions as a diagnostic, without
            // inventing a provider replay/resume or deduplication protocol.
            Some(current - last - 1).filter(|gap| *gap > 0)
        } else {
            None
        };
        self.last = Some(current);
        Ok((current, gap))
    }

    pub(super) fn ensure_valid(&self) -> Result<()> {
        if self.invalid {
            Err(invalid_sequence(self.last, None))
        } else {
            Ok(())
        }
    }
}

fn invalid_sequence(previous: Option<u64>, received: Option<u64>) -> CoreError {
    CoreError::provider(
        None,
        Some("invalid_response_sequence".into()),
        format!("Responses sequence_number must be an unsigned integer and strictly increase within each physical request; previous={previous:?}, received={received:?}"),
    )
}

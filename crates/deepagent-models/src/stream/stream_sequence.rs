//! One bounded admission state per physical Responses request.
use deepagent_core::error::{CoreError, Result};

#[derive(Debug, Default)]
pub(super) enum Sequence {
    #[default]
    Initial,
    Numbered(u64),
    Unnumbered,
}

impl Sequence {
    pub(super) fn accept(&mut self, current: Option<u64>, created: bool) -> Result<Option<u64>> {
        // A stream can opt out only at its opening event. Never synthesize provider
        // sequence numbers or allow a numbered request to lose its ordering checks.
        match (&*self, current) {
            (Self::Initial, None) if created => {
                *self = Self::Unnumbered;
                Ok(None)
            }
            (Self::Unnumbered, None) if !created => Ok(None),
            (Self::Initial, Some(n)) => {
                *self = Self::Numbered(n);
                Ok(None)
            }
            (Self::Numbered(last), Some(n)) if n > *last => {
                let gap = n - last - 1;
                *self = Self::Numbered(n);
                Ok((gap > 0).then_some(gap))
            }
            (_, None) => Err(super::missing_stream_field("sequence_number")),
            (Self::Numbered(last), _) => Err(invalid_sequence(Some(*last), current)),
            _ => Err(invalid_sequence(None, current)),
        }
    }
}

fn invalid_sequence(previous: Option<u64>, received: Option<u64>) -> CoreError {
    CoreError::provider(
        None,
        Some("invalid_response_sequence".into()),
        format!("Responses sequence numbers must strictly increase or be absent throughout a stream starting with response.created; previous={previous:?}, received={received:?}"),
    )
}

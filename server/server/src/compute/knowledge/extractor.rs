//! A graph strategy's entities and relations are read out of each chunk by one of the gateway's chat endpoints, called as a person, as the
//! embeddings are: the gateway's access, budgets, usage and traces apply to every call.

use super::model::{EXTRACT_INSTRUCTION, Extraction, parse_extraction};
use crate::kernel::{
    error::{Error, Result},
    models::Asker,
    state::App,
};

/// How many tokens an answer may have, and how many times a passage is asked about when the answer is not the JSON that was asked for.
const MAX_ANSWER_TOKENS: u32 = 1024;
const ASKS: usize = 2;

pub struct GatewayExtractor<'a> {
    app: &'a App,
    who: Asker<'a>,
    endpoint: &'a str,
    refusal: String,
}

impl<'a> GatewayExtractor<'a> {
    /// `refusal` is what a person is told when the endpoint is not theirs to use (the gateway says only "not found").
    #[must_use]
    pub fn new(app: &'a App, who: Asker<'a>, endpoint: &'a str, refusal: String) -> Self {
        Self {
            app,
            who,
            endpoint,
            refusal,
        }
    }

    /// The entities and relations of one passage.
    ///
    /// # Errors
    /// The gateway refused (see `Models::complete`), or twice the answer was not the JSON that was asked for.
    pub async fn extract(&self, passage: &str) -> Result<Extraction> {
        let mut last = String::new();
        for _ in 0..ASKS {
            let answer = self
                .app
                .models()?
                .complete(
                    self.app,
                    &self.who,
                    self.endpoint,
                    EXTRACT_INSTRUCTION,
                    passage,
                    MAX_ANSWER_TOKENS,
                )
                .await
                .map_err(|e| match e {
                    Error::NotFound(_) => Error::NotFound(self.refusal.clone()),
                    other => other,
                })?;
            match parse_extraction(&answer) {
                Ok(found) => return Ok(found),
                Err(why) => last = why,
            }
        }
        Err(Error::Unavailable(format!(
            "the graph endpoint did not answer the JSON that was asked for ({last})"
        )))
    }
}

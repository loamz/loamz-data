//! Vectors for a knowledge base come from one of the gateway's embedding endpoints (through `App.models`), called as a person (the one who asked for the index, or the
//! one who searches), so the gateway's access, budgets, usage and traces apply to every call. There is no model of ours here.

use std::ops::Range;

use crate::kernel::{
    error::{Error, Result},
    models::{Asker, Embedded},
    state::App,
};

/// A call carries at most this many texts, and at most this many tokens (counted as a quarter of the characters, rounded up), so a provider's
/// limit on one request is not met by a large index.
const MAX_INPUTS: usize = 64;
const MAX_TOKENS: usize = 30_000;

pub struct GatewayEmbedder<'a> {
    app: &'a App,
    who: Asker<'a>,
    endpoint: &'a str,
    refusal: String,
}

impl<'a> GatewayEmbedder<'a> {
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

    /// One vector per text, in order, and the model that made them. Every vector has the same size.
    ///
    /// # Errors
    /// The gateway refused (see `Models::embed`), or two calls answered vectors of different sizes or models.
    pub async fn embed(&self, texts: &[String]) -> Result<Embedded> {
        let mut vectors: Vec<Vec<f32>> = Vec::with_capacity(texts.len());
        let mut model = String::new();
        for range in batches(texts) {
            let part = self
                .app
                .models()?
                .embed(self.app, &self.who, self.endpoint, &texts[range])
                .await
                .map_err(|e| match e {
                    Error::NotFound(_) => Error::NotFound(self.refusal.clone()),
                    other => other,
                })?;
            if !vectors.is_empty()
                && (part.model != model || part.vectors[0].len() != vectors[0].len())
            {
                return Err(Error::Unavailable(
                    "the embedding endpoint changed its model while it was being used".into(),
                ));
            }
            model = part.model;
            vectors.extend(part.vectors);
        }
        Ok(Embedded { vectors, model })
    }
}

fn tokens(text: &str) -> usize {
    text.chars().count().div_ceil(4).max(1)
}

/// The runs of texts that go in one call.
fn batches(texts: &[String]) -> Vec<Range<usize>> {
    let mut out = Vec::new();
    let (mut start, mut used) = (0, 0);
    for (i, text) in texts.iter().enumerate() {
        let cost = tokens(text);
        if i > start && (i - start == MAX_INPUTS || used + cost > MAX_TOKENS) {
            out.push(start..i);
            (start, used) = (i, 0);
        }
        used += cost;
    }
    if start < texts.len() {
        out.push(start..texts.len());
    }
    out
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn calls_are_limited_in_texts_and_in_tokens() {
        let short = vec!["a".to_owned(); 150];
        let runs = batches(&short);
        assert_eq!(runs, vec![0..64, 64..128, 128..150]);
        let long = vec!["x".repeat(40_000); 5];
        let runs = batches(&long);
        assert_eq!(
            runs,
            vec![0..3, 3..5],
            "10 000 tokens each: three fit in 30 000"
        );
        assert!(batches(&[]).is_empty());
        let one = vec!["y".repeat(200_000)];
        assert_eq!(
            batches(&one),
            vec![0..1],
            "a text is never split or dropped"
        );
    }
}

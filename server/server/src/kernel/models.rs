//! Models the server itself calls as a person, for something the person asked for (a knowledge base's embeddings and graph). The kernel only
//! says what such a call is; the AI gateway implements it and `main` hands it to the app, so no feature before the gateway names gateway code.

use async_trait::async_trait;

use super::{
    auth::Identity,
    error::{Error, Result},
    state::App,
};

/// The kinds of endpoint the server calls.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EndpointKind {
    Embedding,
    Chat,
}

impl EndpointKind {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Embedding => "embedding",
            Self::Chat => "chat",
        }
    }
}

/// What an embedding call answered: one vector per input, in order, and the model that made them.
pub struct Embedded {
    pub vectors: Vec<Vec<f32>>,
    pub model: String,
}

/// Who a call is made for: a person, in one workspace. What they may use is decided when the call is made.
pub struct Asker<'a> {
    pub identity: &'a Identity,
    pub workspace: &'a str,
}

#[async_trait]
pub trait Models: Send + Sync {
    /// Is there an endpoint of this name and kind that the person may use? Said as a plain refusal of the input, for a form.
    ///
    /// # Errors
    /// The gateway is not set up, or there is no such endpoint for this person (the same answer for one that is not theirs).
    async fn require(
        &self,
        app: &App,
        who: &Asker<'_>,
        name: &str,
        kind: EndpointKind,
    ) -> Result<()>;

    /// Vectors for these texts from an embedding endpoint, as the person.
    ///
    /// # Errors
    /// The endpoint is not the person's (`NotFound`), a budget is used up, the provider refused or kept throttling, or its answer was not one
    /// vector of numbers per text.
    async fn embed(
        &self,
        app: &App,
        who: &Asker<'_>,
        name: &str,
        inputs: &[String],
    ) -> Result<Embedded>;

    /// What a chat endpoint answers to one instruction and one text, as the person.
    ///
    /// # Errors
    /// As `embed`, and an answer with no text.
    async fn complete(
        &self,
        app: &App,
        who: &Asker<'_>,
        name: &str,
        instruction: &str,
        text: &str,
        max_tokens: u32,
    ) -> Result<String>;
}

impl App {
    /// The models this server calls for people.
    ///
    /// # Errors
    /// None were attached at start (a mistake of the program, not of a person).
    pub fn models(&self) -> Result<&dyn Models> {
        self.models
            .as_deref()
            .ok_or_else(|| Error::Internal("no models are attached to this server".into()))
    }
}

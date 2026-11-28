//! The relay loop: ask the Data server for the next scoring call, carry it to the model server, and hand back what it said.
//!
//! The server holds each call's body only while the call lives, and does not retry a call once this runner has claimed it. So a call
//! is answered once, always: with the model's status and JSON, or with a plain error. Request and response bodies are passed through
//! and never logged; what is logged is only that something went wrong, with the call's id.

use std::{sync::Arc, time::Duration};

use serde::{Deserialize, Serialize};
use serde_json::value::RawValue;
use tokio::sync::Semaphore;

use super::link::{Answer, CONNECTIONS, Link, MAX_BODY};

const POLL_SECONDS: u64 = 20;
const POLL_TIMEOUT: Duration = Duration::from_secs(45);
const RETRY: Duration = Duration::from_secs(2);

/// A claimed call. It has no `Debug` on purpose: its body must never reach a log.
#[derive(Deserialize)]
struct Call {
    id: String,
    body: Box<RawValue>,
}

#[derive(Serialize)]
struct Reply {
    status: u16,
    body: Box<RawValue>,
    content_type: &'static str,
}

/// The server's relay routes for one serve run, as this agent sees them.
#[derive(Clone)]
pub struct Server {
    http: reqwest::Client,
    base: String,
    run: String,
    secret: String,
}

/// A status the server accepts in a reply: final, and with a body.
fn acceptable(status: u16) -> bool {
    matches!(status, 200..=203 | 207..=299 | 400..=599)
}

fn error_reply(status: u16, message: &str) -> Reply {
    let body = serde_json::json!({"error": message}).to_string();
    Reply {
        status,
        body: RawValue::from_string(body).unwrap_or_else(|_| RawValue::NULL.to_owned()),
        content_type: "application/json",
    }
}

/// What the server is told for what the model server said: its status and JSON body if both can be passed on, and otherwise a plain
/// JSON error with the right status (a model server that fails to answer is a bad gateway, one that is too slow a timeout).
fn reply_for(answer: Answer) -> Reply {
    match answer {
        Answer::TimedOut => error_reply(504, "the model server did not answer in time"),
        Answer::Failed => error_reply(502, "the model server could not be reached"),
        Answer::Done { status, body } => {
            let json = String::from_utf8(body)
                .ok()
                .and_then(|text| RawValue::from_string(text).ok());
            match (acceptable(status), json) {
                (true, Some(body)) => Reply {
                    status,
                    body,
                    content_type: "application/json",
                },
                // An error the model server wrote without JSON keeps its status.
                (true, None) if status >= 400 => error_reply(
                    status,
                    "the model server answered with something that is not JSON",
                ),
                _ => error_reply(
                    502,
                    "the model server answered with something that cannot be passed on",
                ),
            }
        }
    }
}

impl Server {
    #[must_use]
    pub fn new(http: reqwest::Client, base: &str, run: &str, secret: &str) -> Self {
        Self {
            http,
            base: base.trim_end_matches('/').to_owned(),
            run: run.to_owned(),
            secret: secret.to_owned(),
        }
    }

    fn url(&self, tail: &str) -> String {
        format!("{}/api/v1/agent/serve/{}/{tail}", self.base, self.run)
    }

    /// Waits up to twenty seconds for a call. `Ok(None)` means none came.
    async fn next(&self) -> Result<Option<Call>, String> {
        let answer = self
            .http
            .post(self.url(&format!("next?wait_s={POLL_SECONDS}")))
            .bearer_auth(&self.secret)
            .timeout(POLL_TIMEOUT)
            .send()
            .await
            .map_err(|e| e.to_string())?;
        match answer.status().as_u16() {
            200 => {
                let bytes = answer.bytes().await.map_err(|e| e.to_string())?;
                if bytes.len() > MAX_BODY + 4096 {
                    return Err("a call is larger than the server promised".into());
                }
                serde_json::from_slice(&bytes)
                    .map(Some)
                    .map_err(|_| "a call from the server is not readable".to_owned())
            }
            204 => Ok(None),
            status => Err(format!("the server answered {status}")),
        }
    }

    async fn respond(&self, id: &str, reply: &Reply) {
        for attempt in 1..=3_u64 {
            match self
                .http
                .post(self.url(&format!("respond/{id}")))
                .bearer_auth(&self.secret)
                .timeout(Duration::from_secs(30))
                .json(reply)
                .send()
                .await
            {
                // Taken, or the call is already over (it timed out on the server's side): nothing more to say either way.
                Ok(r) if r.status().is_success() || r.status().as_u16() == 404 => return,
                Ok(r) => {
                    tracing::warn!(call = id, status = r.status().as_u16(), "answer not taken");
                }
                Err(e) => tracing::warn!(call = id, error = %e, "answer not delivered"),
            }
            tokio::time::sleep(Duration::from_secs(attempt)).await;
        }
    }

    /// Carries every call until the task is stopped. Up to eight are in flight; a trouble reaching the server is waited out.
    pub async fn relay(&self, link: Arc<Link>) {
        let slots = Arc::new(Semaphore::new(CONNECTIONS));
        loop {
            let Ok(slot) = Arc::clone(&slots).acquire_owned().await else {
                return;
            };
            match self.next().await {
                Ok(Some(call)) => {
                    let (server, link) = (self.clone(), Arc::clone(&link));
                    tokio::spawn(async move {
                        let reply = if call.body.get().len() > MAX_BODY {
                            error_reply(413, "the request is too large")
                        } else {
                            reply_for(link.call(call.body.get().as_bytes()).await)
                        };
                        server.respond(&call.id, &reply).await;
                        drop(slot);
                    });
                }
                Ok(None) => drop(slot),
                Err(why) => {
                    drop(slot);
                    tracing::warn!(error = why, "could not ask for the next call");
                    tokio::time::sleep(RETRY).await;
                }
            }
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn done(status: u16, body: &[u8]) -> Answer {
        Answer::Done {
            status,
            body: body.to_vec(),
        }
    }

    #[test]
    fn what_the_model_said_is_passed_on_when_it_can_be() {
        let reply = reply_for(done(200, b"{\"predictions\": [1.5]}"));
        assert_eq!(
            (reply.status, reply.body.get()),
            (200, "{\"predictions\": [1.5]}")
        );
        let reply = reply_for(done(400, b"{\"error_code\":\"BAD_REQUEST\"}"));
        assert_eq!(reply.status, 400);
        assert_eq!(reply.content_type, "application/json");
    }

    #[test]
    fn what_cannot_be_passed_on_becomes_a_plain_error() {
        // Not JSON: an error keeps its status, anything else is a bad gateway.
        assert_eq!(reply_for(done(500, b"boom")).status, 500);
        assert_eq!(reply_for(done(422, b"")).status, 422);
        assert_eq!(reply_for(done(200, b"not json")).status, 502);
        assert_eq!(reply_for(done(200, &[0xff, 0xfe])).status, 502);
        // A status the server would refuse.
        for status in [100, 204, 205, 206, 301, 304] {
            assert_eq!(reply_for(done(status, b"{}")).status, 502, "{status}");
        }
        assert_eq!(reply_for(Answer::TimedOut).status, 504);
        assert_eq!(reply_for(Answer::Failed).status, 502);
        // Every reply is itself valid JSON the server can read.
        for answer in [Answer::TimedOut, Answer::Failed, done(200, b"x")] {
            let text = serde_json::to_string(&reply_for(answer)).unwrap();
            assert!(serde_json::from_str::<serde_json::Value>(&text).is_ok());
        }
    }

    #[test]
    fn a_claimed_call_is_read_as_the_server_writes_it() {
        let call: Call = serde_json::from_str(
            r#"{"id":"c1","body":{"dataframe_split":{"columns":["a"],"data":[[1]]}},"content_type":"application/json"}"#,
        )
        .unwrap();
        assert_eq!(call.id, "c1");
        assert_eq!(
            call.body.get(),
            r#"{"dataframe_split":{"columns":["a"],"data":[[1]]}}"#
        );
    }
}

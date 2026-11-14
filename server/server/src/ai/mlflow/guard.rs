//! What a trace may carry before it is kept (proposal 0008, amendment 5). Pure: bytes in, bytes or a refusal out.
//!
//! A trace is what a program saw while it ran, so it can hold anything: a token in a header, a password in a connection string, a
//! person's data in a prompt. Two rules, both failing closed:
//! 1. **Nothing that looks like a secret is stored.** One hit refuses the whole trace; there is no clever clean-up, because a redaction
//!    that misses one spelling leaks it.
//! 2. **Content is off unless the experiment turned it on.** The inputs and outputs of each span are replaced by a note; names, timings,
//!    status and the other attributes stay, which is what tracing is for.

use serde_json::Value;

/// The note that stands where content was not kept.
pub const NOT_KEPT: &str = "\"[content not kept: turn it on for this experiment]\"";

/// The most nesting a trace may have, so a hostile document cannot exhaust the stack.
const MAX_DEPTH: usize = 64;

/// Attribute keys that hold what a span saw or returned.
const CONTENT_KEYS: [&str; 4] = [
    "mlflow.spanInputs",
    "mlflow.spanOutputs",
    "request_preview",
    "response_preview",
];

/// Object keys whose value is a credential, whatever it looks like.
const SECRET_KEYS: [&str; 12] = [
    "authorization",
    "cookie",
    "set-cookie",
    "proxy-authorization",
    "x-api-key",
    "api_key",
    "apikey",
    "password",
    "passwd",
    "secret",
    "client_secret",
    "private_key",
];

/// Why a trace was refused. The message names the kind of thing found, never the thing.
#[derive(Debug, PartialEq, Eq)]
pub struct Refused(pub &'static str);

/// Checks a trace's JSON and, unless `keep_content`, removes the content of its spans. Returns the bytes to keep.
///
/// # Errors
/// The document is not JSON, is too deep, or holds something that looks like a secret.
pub fn scrub(bytes: &[u8], keep_content: bool) -> Result<Vec<u8>, Refused> {
    let mut doc: Value =
        serde_json::from_slice(bytes).map_err(|_| Refused("a trace is a JSON document"))?;
    if !keep_content {
        drop_content(&mut doc);
    }
    check(&doc, 0)?;
    serde_json::to_vec(&doc).map_err(|_| Refused("a trace is a JSON document"))
}

/// Checks one string (a name, a value) for a credential.
///
/// # Errors
/// It looks like one.
pub fn text(s: &str) -> Result<(), Refused> {
    looks_secret(s)
}

/// Whether a key names a credential (so a value under it is refused, whatever it looks like).
#[must_use]
pub fn secret_key(key: &str) -> bool {
    let key = key.to_ascii_lowercase();
    SECRET_KEYS.iter().any(|s| key == *s)
}

/// Whether a span attribute holds what the span saw or returned.
#[must_use]
pub fn content_key(key: &str) -> bool {
    CONTENT_KEYS.contains(&key)
}

/// The most nesting a trace may have.
pub const DEPTH: usize = MAX_DEPTH;

fn drop_content(doc: &mut Value) {
    match doc {
        Value::Object(map) => {
            for key in CONTENT_KEYS {
                if let Some(v) = map.get_mut(key) {
                    *v = Value::String(NOT_KEPT.to_owned());
                }
            }
            for v in map.values_mut() {
                drop_content(v);
            }
        }
        Value::Array(items) => items.iter_mut().for_each(drop_content),
        _ => {}
    }
}

fn check(v: &Value, depth: usize) -> Result<(), Refused> {
    if depth > MAX_DEPTH {
        return Err(Refused("a trace is nested too deeply"));
    }
    match v {
        Value::String(s) => looks_secret(s),
        Value::Array(items) => items.iter().try_for_each(|i| check(i, depth + 1)),
        Value::Object(map) => {
            for (k, value) in map {
                let key = k.to_ascii_lowercase();
                let holds_something = match value {
                    Value::String(s) => !s.is_empty(),
                    Value::Null | Value::Bool(_) => false,
                    _ => true,
                };
                if holds_something && SECRET_KEYS.iter().any(|s| key == *s) {
                    return Err(Refused("a credential is in the trace"));
                }
                looks_secret(k)?;
                check(value, depth + 1)?;
            }
            Ok(())
        }
        _ => Ok(()),
    }
}

/// Strings that are, or contain, a credential in a well-known shape.
fn looks_secret(s: &str) -> Result<(), Refused> {
    let lower = s.to_ascii_lowercase();
    let found = lower.contains("-----begin") && lower.contains("private key-----")
        || has_run(s, "AKIA", 16, |c| {
            c.is_ascii_uppercase() || c.is_ascii_digit()
        })
        || has_run(s, "ghp_", 30, |c| c.is_ascii_alphanumeric())
        || has_run(s, "lsp_", 16, |c| c.is_ascii_alphanumeric())
        || has_run(s, "jt_", 16, |c| c.is_ascii_alphanumeric())
        || has_run(s, "sk-", 20, |c| {
            c.is_ascii_alphanumeric() || c == '-' || c == '_'
        })
        || bearer(&lower)
        || is_jwt(s)
        || connection_string(s);
    if found {
        Err(Refused("a credential is in the trace"))
    } else {
        Ok(())
    }
}

/// `prefix` followed by at least `min` characters that pass `ok`, at the start of a word.
fn has_run(s: &str, prefix: &str, min: usize, ok: impl Fn(char) -> bool) -> bool {
    let mut from = 0;
    while let Some(at) = s[from..].find(prefix) {
        let start = from + at;
        let word_start = s[..start]
            .chars()
            .next_back()
            .is_none_or(|c| !c.is_ascii_alphanumeric());
        let run = s[start + prefix.len()..]
            .chars()
            .take_while(|c| ok(*c))
            .count();
        if word_start && run >= min {
            return true;
        }
        from = start + prefix.len();
    }
    false
}

/// `bearer <token>` or `basic <token>`, as in an Authorization header written into text.
fn bearer(lower: &str) -> bool {
    ["bearer ", "basic "].iter().any(|w| {
        lower.match_indices(w).any(|(i, _)| {
            lower[i + w.len()..]
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric() || "._~+/=-".contains(*c))
                .count()
                >= 16
        })
    })
}

/// Three long base64url parts, the first starting `eyJ` (`{"`).
fn is_jwt(s: &str) -> bool {
    s.split(|c: char| c.is_whitespace() || "\"'(),;".contains(c))
        .any(|word| {
            let parts: Vec<&str> = word.split('.').collect();
            parts.len() == 3
                && parts[0].starts_with("eyJ")
                && parts.iter().all(|p| {
                    p.len() >= 10
                        && p.chars()
                            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
                })
        })
}

/// `scheme://user:password@host`.
fn connection_string(s: &str) -> bool {
    s.match_indices("://").any(|(i, _)| {
        let rest = &s[i + 3..];
        let end = rest
            .find(|c: char| c == '/' || c.is_whitespace() || c == '"')
            .unwrap_or(rest.len());
        let authority = &rest[..end];
        authority
            .split_once('@')
            .is_some_and(|(login, _)| login.contains(':') && !login.ends_with(':'))
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use serde_json::json;

    use super::*;

    fn trace(attrs: &Value) -> Vec<u8> {
        serde_json::to_vec(&json!({"spans": [{"name": "work", "attributes": attrs}]})).unwrap()
    }

    #[test]
    fn content_is_dropped_unless_the_experiment_keeps_it() {
        let t = trace(
            &json!({"mlflow.spanInputs": "{\"q\": \"a person's question\"}", "mlflow.spanType": "\"CHAIN\""}),
        );
        let kept = scrub(&t, false).unwrap();
        let text = String::from_utf8(kept).unwrap();
        assert!(!text.contains("a person's question"), "{text}");
        assert!(text.contains("CHAIN") && text.contains("work"));
        let all = String::from_utf8(scrub(&t, true).unwrap()).unwrap();
        assert!(all.contains("a person's question"));
    }

    #[test]
    fn what_looks_like_a_secret_refuses_the_whole_trace_even_with_content_on() {
        for bad in [
            "-----BEGIN RSA PRIVATE KEY----- abc", // pragma: allowlist secret
            "key AKIAABCDEFGHIJKLMNOP end",        // pragma: allowlist secret
            "Authorization: Bearer abcdefghijklmnopqrstuv", // pragma: allowlist secret
            "token ghp_abcdefghijklmnopqrstuvwxyz0123456789", // pragma: allowlist secret
            "lsp_0123456789abcdefghij",            // pragma: allowlist secret
            "eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxMjM0NTY3ODkwIn0.dBjftJeZ4CVPmB92K27uhbUJU1p1r", // pragma: allowlist secret
            "postgres://data:hunter2@db.internal:5432/data", // pragma: allowlist secret
            "sk-abcdefghijklmnopqrstuvwxyz",                 // pragma: allowlist secret
        ] {
            let t = trace(&json!({"note": bad}));
            assert_eq!(
                scrub(&t, true),
                Err(Refused("a credential is in the trace")),
                "{bad}"
            );
        }
        let t = serde_json::to_vec(&json!({"headers": {"Authorization": "x"}})).unwrap();
        assert!(scrub(&t, true).is_err());
        let t = serde_json::to_vec(&json!({"headers": {"cookie": "a=b"}})).unwrap();
        assert!(scrub(&t, true).is_err());
    }

    #[test]
    fn ordinary_text_passes() {
        for fine in [
            "the bearer of the news",
            "postgres://db.internal:5432/data",
            "a password was reset",
            "https://example.org/a/b?x=1",
            "user@example.org",
        ] {
            assert!(
                scrub(&trace(&json!({"note": fine})), true).is_ok(),
                "{fine}"
            );
        }
        // An empty credential field is not a credential.
        let t = serde_json::to_vec(&json!({"password": ""})).unwrap();
        assert!(scrub(&t, true).is_ok());
    }

    #[test]
    fn not_json_and_too_deep_are_refused() {
        assert!(scrub(b"not json", true).is_err());
        let mut deep = String::new();
        for _ in 0..100 {
            deep.push('[');
        }
        for _ in 0..100 {
            deep.push(']');
        }
        assert!(scrub(deep.as_bytes(), true).is_err());
    }
}

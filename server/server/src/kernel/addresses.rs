//! Where a notification may go: checked when it is saved and again when it is sent.

use lettre::Address;

use super::{
    error::{Error, Result},
    secrets::SecretRef,
};

/// A recipient is one plain address: nothing in it may end a line or add another command or header.
#[must_use]
pub fn valid_recipient(address: &str) -> bool {
    !address
        .chars()
        .any(|c| c.is_control() || c.is_whitespace() || matches!(c, '<' | '>' | ',' | ';' | '"'))
        && address.parse::<Address>().is_ok()
}

/// A webhook's address is a secret kept for one workspace: `webhooks/<workspace id>/<name>#<key>`. A reference to any other secret of the
/// installation is not one of its webhooks.
///
/// # Errors
/// Not a reference to this workspace's own webhook secrets.
pub fn webhook_reference(workspace: &str, reference: &str) -> Result<SecretRef> {
    let refused = || {
        Error::Invalid(format!(
            "a webhook is a secret of this workspace: webhooks/{workspace}/<name>#<key>"
        ))
    };
    let parsed: SecretRef = reference.parse().map_err(|_| refused())?;
    let own = parsed
        .path
        .strip_prefix("webhooks/")
        .and_then(|rest| rest.strip_prefix(workspace))
        .is_some_and(|rest| rest.len() > 1 && rest.starts_with('/'));
    if own { Ok(parsed) } else { Err(refused()) }
}

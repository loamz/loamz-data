//! The shared notifier: webhooks and email for alerts, jobs and pipelines.

use std::{
    net::{IpAddr, SocketAddr},
    str::FromStr,
    time::Duration,
};

use lettre::{
    AsyncSmtpTransport, AsyncTransport, Message, Tokio1Executor, message::header::ContentType,
};

use super::model::NotifyConfig;
use crate::kernel::{
    addresses::{valid_recipient, webhook_reference},
    error::{Error, Result},
    state::App,
};

pub struct Notify;

impl Notify {
    /// Sends a notification via `webhook` or `email`.
    ///
    /// # Errors
    /// Invalid target, DNS or private-address rejection, vault resolution failure, or delivery failure.
    pub async fn send(
        app: &App,
        workspace: &str,
        to: &NotifyConfig,
        payload: &serde_json::Value,
    ) -> Result<()> {
        match to {
            NotifyConfig::Webhook { reference } => {
                send_webhook(app, workspace, reference, payload).await
            }
            NotifyConfig::Email { to } => send_email(app, to, payload).await,
        }
    }
}

pub fn parse_webhook_url(raw: &str) -> Result<reqwest::Url> {
    let url = reqwest::Url::parse(raw)
        .map_err(|_| Error::Invalid("the webhook address is not a URL".into()))?;
    if url.scheme() != "https"
        || url.host_str().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.fragment().is_some()
    {
        return Err(Error::Invalid(
            "the webhook address must be public HTTPS".into(),
        ));
    }
    if let Some(host) = url.host_str()
        && let Ok(ip) = IpAddr::from_str(host)
        && !public_ip(ip)
    {
        return Err(Error::Invalid(
            "the webhook address must use a public IP".into(),
        ));
    }
    Ok(url)
}

pub async fn webhook_client(raw: &str) -> Result<(reqwest::Url, reqwest::Client)> {
    let url = parse_webhook_url(raw)?;
    let Some(host) = url.host_str() else {
        return Err(Error::Invalid(
            "the webhook address must be public HTTPS".into(),
        ));
    };
    let port = url.port_or_known_default().unwrap_or(443);
    let addresses: Vec<SocketAddr> = if let Ok(ip) = IpAddr::from_str(host) {
        vec![SocketAddr::new(ip, port)]
    } else {
        tokio::time::timeout(
            Duration::from_secs(2),
            tokio::net::lookup_host((host, port)),
        )
        .await
        .map_err(|_| Error::Unavailable("the webhook host lookup timed out".into()))?
        .map_err(|_| Error::Invalid("the webhook host could not be resolved".into()))?
        .collect()
    };
    if addresses.is_empty() || addresses.iter().any(|address| !public_ip(address.ip())) {
        return Err(Error::Invalid(
            "the webhook host must resolve only to public addresses".into(),
        ));
    }
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(5))
        .redirect(reqwest::redirect::Policy::none())
        .resolve(host, addresses[0])
        .build()
        .map_err(|_| Error::Unavailable("the webhook client could not be created".into()))?;
    Ok((url, client))
}

#[must_use]
pub fn public_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => {
            let [a, b, c, _] = ip.octets();
            !(a == 0
                || a == 10
                || a == 127
                || (a == 100 && (64..=127).contains(&b))
                || (a == 169 && b == 254)
                || (a == 172 && (16..=31).contains(&b))
                || (a == 192 && b == 168)
                || (a == 192 && b == 0 && c == 0)
                || (a == 192 && b == 0 && c == 2)
                || (a == 192 && b == 88 && c == 99)
                || (a == 198 && (b == 18 || b == 19 || b == 51))
                || (a == 203 && b == 0 && c == 113)
                || a >= 224)
        }
        IpAddr::V6(ip) => {
            let s = ip.segments();
            s[0] & 0xe000 == 0x2000
                && !(s[0] == 0x2001 && (s[1] <= 0x01ff || s[1] == 0x0db8))
                && s[0] != 0x2002
        }
    }
}

async fn send_webhook(
    app: &App,
    workspace: &str,
    target: &str,
    payload: &serde_json::Value,
) -> Result<()> {
    // Checked again when sent: a reference saved before the rule is not followed.
    let reference = webhook_reference(workspace, target)?;
    let vault = app.vault.as_deref().ok_or_else(|| {
        Error::Unavailable("this installation has no vault for webhook secrets".into())
    })?;
    let raw = vault
        .get(&reference)
        .await
        .map_err(|_| Error::Unavailable("the webhook secret could not be read".into()))?;
    let (url, client) = webhook_client(&raw).await?;

    let mut last_err = None;
    for attempt in 0..3 {
        if attempt > 0 {
            tokio::time::sleep(Duration::from_millis(50 * (1 << attempt))).await;
        }
        let mut req = client.post(url.clone()).json(payload);
        if let Some(id) = payload.get("id").and_then(serde_json::Value::as_str) {
            req = req.header("Idempotency-Key", id);
        }
        match req.send().await {
            Ok(resp) if resp.status().is_success() => return Ok(()),
            Ok(resp) => {
                last_err = Some(format!("webhook returned status {}", resp.status()));
            }
            Err(e) => {
                last_err = Some(format!("webhook send error: {e}"));
            }
        }
    }
    Err(Error::Unavailable(
        last_err.unwrap_or_else(|| "webhook delivery failed".into()),
    ))
}

async fn send_email(app: &App, to: &[String], payload: &serde_json::Value) -> Result<()> {
    let Some((url, from)) = &app.mail else {
        return Err(Error::Unavailable(
            "this installation has no mail server".into(),
        ));
    };
    if to.is_empty() || !to.iter().all(|a| valid_recipient(a)) {
        return Err(Error::Invalid("a recipient is not an email address".into()));
    }
    let text = |key: &str| payload.get(key).and_then(serde_json::Value::as_str);
    let subject = text("subject").map_or_else(
        || {
            format!(
                "[Loamz Alert] {}: {}",
                text("name").unwrap_or("Alert"),
                text("state").unwrap_or("triggered")
            )
        },
        str::to_owned,
    );
    let body = text("body").map_or_else(
        || {
            format!(
                "Alert '{}' triggered.\nValue: {}\nVerdict: {}\nPayload: {payload}",
                text("name").unwrap_or(""),
                text("value").unwrap_or(""),
                text("verdict").unwrap_or("")
            )
        },
        str::to_owned,
    );
    let unusable = || Error::Internal("the mail could not be written".into());
    let mut message = Message::builder()
        .from(from.parse().map_err(|_| unusable())?)
        .subject(subject.replace(char::is_control, " "))
        .header(ContentType::TEXT_PLAIN);
    for address in to {
        message = message.to(address.parse().map_err(|_| unusable())?);
    }
    let message = message.body(body).map_err(|_| unusable())?;
    // The address was checked when the settings were read: TLS, except to this machine.
    let transport = AsyncSmtpTransport::<Tokio1Executor>::from_url(url)
        .map_err(|_| Error::Unavailable("the mail server address is not usable".into()))?
        .timeout(Some(Duration::from_secs(10)))
        .build();
    let mut last = String::new();
    for attempt in 0..3 {
        if attempt > 0 {
            tokio::time::sleep(Duration::from_millis(50 * (1 << attempt))).await;
        }
        match transport.send(message.clone()).await {
            Ok(_) => return Ok(()),
            Err(e) => last = e.to_string(),
        }
    }
    Err(Error::Unavailable(format!("email delivery failed: {last}")))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn webhook_address_must_be_https_without_credentials_or_fragments() {
        assert!(parse_webhook_url("https://hooks.example.test/path").is_ok());
        for address in [
            "http://hooks.example.test/path",
            "https://user:pass@hooks.example.test/path",
            "https://hooks.example.test/path#fragment",
            "https://127.0.0.1/hook",
        ] {
            assert!(parse_webhook_url(address).is_err(), "{address}");
        }
    }

    #[test]
    fn webhook_dns_rejects_non_public_addresses() {
        for address in [
            "127.0.0.1",
            "10.0.0.1",
            "172.20.1.1",
            "192.168.1.1",
            "169.254.169.254",
            "::1",
            "fd00::1",
            "2001:10::1",
            "2001:db8::1",
            "2002:0808:0808::1",
        ] {
            assert!(!public_ip(address.parse().unwrap()), "{address}");
        }
        assert!(public_ip("93.184.216.34".parse().unwrap()));
        assert!(public_ip("2606:4700:4700::1111".parse().unwrap()));
    }

    #[tokio::test]
    async fn webhook_client_refuses_loopback_without_sending() {
        assert!(webhook_client("https://127.0.0.1/hook").await.is_err());
    }
}

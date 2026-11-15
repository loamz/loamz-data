//! The shared notifier: webhooks and email for alerts, schedules, jobs and pipelines.

use std::{
    net::{IpAddr, SocketAddr},
    str::FromStr,
    time::Duration,
};

use base64::Engine;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

use crate::kernel::{
    error::{Error, Result},
    secrets::SecretRef,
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
        kind: &str,
        target: &str,
        payload: &serde_json::Value,
    ) -> Result<()> {
        match kind {
            "webhook" => send_webhook(app, target, payload).await,
            "email" => send_email(app, target, payload).await,
            other => Err(Error::Invalid(format!(
                "unknown notification kind '{other}'"
            ))),
        }
    }
}

/// Standalone function for convenience.
pub async fn send(app: &App, kind: &str, target: &str, payload: &serde_json::Value) -> Result<()> {
    Notify::send(app, kind, target, payload).await
}

/// Helper for lifecycle schedule alerts.
pub async fn deliver_schedule_alert(
    app: &App,
    id: &str,
    schedule_id: &str,
    run_id: &str,
    created_ms: i64,
    reference: &str,
) -> bool {
    let payload = serde_json::json!({
        "id": id,
        "schedule_id": schedule_id,
        "run_id": run_id,
        "state": "failed",
        "created_ms": created_ms,
    });
    Notify::send(app, "webhook", reference, &payload)
        .await
        .is_ok()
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

async fn send_webhook(app: &App, target: &str, payload: &serde_json::Value) -> Result<()> {
    let reference: SecretRef = target.parse().map_err(|_| {
        Error::Invalid("webhook target must be a valid vault secret reference".into())
    })?;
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

async fn resolve_smtp_url(app: &App) -> Result<String> {
    let ref_str =
        std::env::var("LOAMZ_DATA_SMTP_URL_REF").unwrap_or_else(|_| "loamz-data/smtp#url".into());
    if !ref_str.trim().is_empty() {
        if let Ok(secret_ref) = ref_str.parse::<SecretRef>()
            && let Some(vault) = app.vault.as_deref()
            && let Ok(val) = vault.get(&secret_ref).await
        {
            return Ok(val);
        }
        if ref_str.starts_with("smtp://") || ref_str.starts_with("smtps://") {
            return Ok(ref_str);
        }
    }
    if let Ok(url_str) = std::env::var("LOAMZ_DATA_SMTP_URL")
        && !url_str.trim().is_empty()
    {
        return Ok(url_str);
    }
    Err(Error::Unavailable(
        "no SMTP URL configured; set LOAMZ_DATA_SMTP_URL_REF in vault or LOAMZ_DATA_SMTP_URL"
            .into(),
    ))
}

async fn send_email(app: &App, target: &str, payload: &serde_json::Value) -> Result<()> {
    let raw_url = resolve_smtp_url(app).await?;
    let url = reqwest::Url::parse(&raw_url)
        .map_err(|_| Error::Invalid("configured SMTP URL is invalid".into()))?;

    let recipients: Vec<String> = if let Ok(serde_json::Value::Array(arr)) =
        serde_json::from_str::<serde_json::Value>(target)
    {
        arr.into_iter()
            .filter_map(|v| v.as_str().map(str::to_owned))
            .collect()
    } else if target.contains(',') {
        target
            .split(',')
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty())
            .collect()
    } else {
        vec![target.trim().to_owned()]
    };

    if recipients.is_empty() {
        return Err(Error::Invalid("no recipients specified for email".into()));
    }

    let default_subject = format!(
        "[Loamz Alert] {}: {}",
        payload
            .get("name")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("Alert"),
        payload
            .get("state")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("triggered")
    );
    let subject = payload
        .get("subject")
        .and_then(serde_json::Value::as_str)
        .unwrap_or(&default_subject);

    let default_body = format!(
        "Alert '{}' triggered.\nValue: {}\nVerdict: {}\nPayload: {}",
        payload
            .get("name")
            .and_then(serde_json::Value::as_str)
            .unwrap_or(""),
        payload
            .get("value")
            .and_then(serde_json::Value::as_str)
            .unwrap_or(""),
        payload
            .get("verdict")
            .and_then(serde_json::Value::as_str)
            .unwrap_or(""),
        payload
    );
    let body = payload
        .get("body")
        .and_then(serde_json::Value::as_str)
        .unwrap_or(&default_body);

    let from = std::env::var("LOAMZ_DATA_SMTP_FROM").unwrap_or_else(|_| "alerts@loamz.test".into());

    let mut last_err = None;
    for attempt in 0..3 {
        if attempt > 0 {
            tokio::time::sleep(Duration::from_millis(50 * (1 << attempt))).await;
        }
        match send_smtp(&url, &from, &recipients, subject, body).await {
            Ok(()) => return Ok(()),
            Err(e) => last_err = Some(e),
        }
    }
    Err(last_err.unwrap_or_else(|| Error::Unavailable("email delivery failed".into())))
}

#[allow(clippy::too_many_lines)]
async fn send_smtp(
    url: &reqwest::Url,
    from: &str,
    recipients: &[String],
    subject: &str,
    body: &str,
) -> Result<()> {
    let host = url
        .host_str()
        .ok_or_else(|| Error::Invalid("SMTP URL missing host".into()))?;
    let port = url.port().unwrap_or(25);

    let mut stream = tokio::net::TcpStream::connect((host, port))
        .await
        .map_err(|e| Error::Unavailable(format!("smtp connect error: {e}")))?;

    let (reader, mut writer) = stream.split();
    let mut reader = BufReader::new(reader);
    let mut line = String::new();

    // 220 banner
    line.clear();
    reader
        .read_line(&mut line)
        .await
        .map_err(|e| Error::Unavailable(e.to_string()))?;
    if !line.starts_with("220") {
        return Err(Error::Unavailable(format!(
            "smtp server greeting failed: {line}"
        )));
    }

    // EHLO
    writer
        .write_all(b"EHLO loamz-data\r\n")
        .await
        .map_err(|e| Error::Unavailable(e.to_string()))?;
    writer
        .flush()
        .await
        .map_err(|e| Error::Unavailable(e.to_string()))?;

    loop {
        line.clear();
        reader
            .read_line(&mut line)
            .await
            .map_err(|e| Error::Unavailable(e.to_string()))?;
        if line.starts_with("250 ") {
            break;
        }
        if !line.starts_with("250-") {
            return Err(Error::Unavailable(format!("ehlo failed: {line}")));
        }
    }

    // AUTH if user/password
    let username = url.username();
    let password = url.password();
    if !username.is_empty() {
        let mut auth_bytes = Vec::new();
        auth_bytes.push(0);
        auth_bytes.extend_from_slice(username.as_bytes());
        auth_bytes.push(0);
        if let Some(pass) = password {
            auth_bytes.extend_from_slice(pass.as_bytes());
        }
        let encoded = base64::engine::general_purpose::STANDARD.encode(&auth_bytes);
        writer
            .write_all(format!("AUTH PLAIN {encoded}\r\n").as_bytes())
            .await
            .map_err(|e| Error::Unavailable(e.to_string()))?;
        writer
            .flush()
            .await
            .map_err(|e| Error::Unavailable(e.to_string()))?;
        line.clear();
        reader
            .read_line(&mut line)
            .await
            .map_err(|e| Error::Unavailable(e.to_string()))?;
        if !line.starts_with("235") {
            return Err(Error::Unavailable(format!("smtp auth failed: {line}")));
        }
    }

    // MAIL FROM
    writer
        .write_all(format!("MAIL FROM:<{from}>\r\n").as_bytes())
        .await
        .map_err(|e| Error::Unavailable(e.to_string()))?;
    writer
        .flush()
        .await
        .map_err(|e| Error::Unavailable(e.to_string()))?;
    line.clear();
    reader
        .read_line(&mut line)
        .await
        .map_err(|e| Error::Unavailable(e.to_string()))?;
    if !line.starts_with("250") {
        return Err(Error::Unavailable(format!("mail from failed: {line}")));
    }

    // RCPT TO
    for rcpt in recipients {
        writer
            .write_all(format!("RCPT TO:<{rcpt}>\r\n").as_bytes())
            .await
            .map_err(|e| Error::Unavailable(e.to_string()))?;
        writer
            .flush()
            .await
            .map_err(|e| Error::Unavailable(e.to_string()))?;
        line.clear();
        reader
            .read_line(&mut line)
            .await
            .map_err(|e| Error::Unavailable(e.to_string()))?;
        if !line.starts_with("250") && !line.starts_with("251") {
            return Err(Error::Unavailable(format!("rcpt to failed: {line}")));
        }
    }

    // DATA
    writer
        .write_all(b"DATA\r\n")
        .await
        .map_err(|e| Error::Unavailable(e.to_string()))?;
    writer
        .flush()
        .await
        .map_err(|e| Error::Unavailable(e.to_string()))?;
    line.clear();
    reader
        .read_line(&mut line)
        .await
        .map_err(|e| Error::Unavailable(e.to_string()))?;
    if !line.starts_with("354") {
        return Err(Error::Unavailable(format!("data command rejected: {line}")));
    }

    let to_hdr = recipients.join(", ");
    let msg = format!(
        "From: {from}\r\nTo: {to_hdr}\r\nSubject: {subject}\r\nContent-Type: text/plain; charset=utf-8\r\n\r\n{body}\r\n.\r\n"
    );
    writer
        .write_all(msg.as_bytes())
        .await
        .map_err(|e| Error::Unavailable(e.to_string()))?;
    writer
        .flush()
        .await
        .map_err(|e| Error::Unavailable(e.to_string()))?;
    line.clear();
    reader
        .read_line(&mut line)
        .await
        .map_err(|e| Error::Unavailable(e.to_string()))?;
    if !line.starts_with("250") {
        return Err(Error::Unavailable(format!("message data rejected: {line}")));
    }

    let _ = writer.write_all(b"QUIT\r\n").await;
    let _ = writer.flush().await;

    Ok(())
}

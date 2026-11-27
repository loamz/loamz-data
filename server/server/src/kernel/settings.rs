//! Deployment settings, read once at start and checked. Everything that identifies who may do what lives in the identity
//! provider and in the database, never here: these settings say only where things are.

use std::{net::SocketAddr, path::PathBuf, sync::Arc};

use loamz_lake::{
    grants::{Issuer, R2Issuer, StsIssuer},
    objects::{Bucket, Store},
};

use super::{
    directory::{Directory, Keycloak},
    secrets::{Login, OpenBao, SecretRef, SecretStore},
};

#[derive(Clone, Debug)]
pub struct Settings {
    pub listen: SocketAddr,
    pub database_url: String,
    /// Where the bytes of volumes and tables live.
    pub storage: Storage,
    /// The Keycloak realm that signs people in, such as `https://auth.loamz.com/realms/loamz`.
    pub issuer: String,
    /// Operator explicitly allows private customer storage endpoints.
    pub storage_allow_private: bool,
    /// Address of the TLS proxy that overwrites X-Forwarded-Proto.
    pub storage_tls_proxy: Option<std::net::IpAddr>,
    /// Allows plain HTTP for the explicitly configured development stack only.
    pub storage_allow_http_dev: bool,
    pub max_upload_bytes: u64,
    /// Maximum bytes in an ordinary request body.
    pub max_json_body_bytes: usize,
    /// Per-identity request refill rate.
    pub rate_limit_per_minute: u32,
    /// Per-identity request burst.
    pub rate_limit_burst: u32,
    /// Maximum queued and running SQL statements and jobs per organization.
    pub max_active_runs: i64,
    /// The built web app, served by this server when set.
    pub web_dir: Option<PathBuf>,
    /// The token serverless compute endpoints expect, by reference.
    pub serverless_token: Option<SecretRef>,
    /// The https address of the deployed serverless SQL endpoint (Modal), so compute can be created without typing it.
    pub serverless_endpoint: Option<String>,
    /// The upstream `MLflow` server's address (`LOAMZ_DATA_MLFLOW_URL`), which must be reachable only from this server.
    pub mlflow_url: Option<String>,
    /// The one code editor of a development machine (`LOAMZ_DATA_IDE_UPSTREAM`, such as `127.0.0.1:3100`). None: no editor is set up here.
    pub ide_upstream: Option<String>,
    /// An image to start one editor per person from (`LOAMZ_DATA_IDE_IMAGE`), with where the editor reaches this API (`LOAMZ_DATA_IDE_API_URL`) and the console
    /// (`LOAMZ_DATA_IDE_CONSOLE_URL`). Needs the Docker command line: development and the first beta host.
    pub ide_image: Option<(String, String, String)>,
    /// Minutes with no browser connected after which a person's editor is stopped (`LOAMZ_DATA_IDE_IDLE_MINUTES`, default 30; 0 never).
    pub ide_idle_minutes: u64,
    /// The git hosts people may save a sign-in for (`LOAMZ_DATA_GIT_HOSTS`, comma separated; default github.com, gitlab.com, bitbucket.org).
    pub git_hosts: Vec<String>,
    /// Keycloak clients that act for people (the agents server): a person's token issued to one is that agent acting for them.
    pub agent_clients: Vec<String>,
    /// The Keycloak service-account client the server uses to create organizations and people, and its secret by reference.
    /// Without the reference, the directory is not connected: only people already in Keycloak can sign in.
    pub directory_client: String,
    pub directory_secret: Option<SecretRef>,
    /// The token a monitoring system scrapes `/metrics` with, by reference. Without it there is no such route.
    pub metrics_token: Option<SecretRef>,
    /// The key the door signs people's identity with for `MLflow`'s own access control (`LOAMZ_DATA_MLFLOW_DOOR_KEY_REF`), the same key
    /// `deploy/mlflow/loamz_auth.py` verifies with. Set: `MLflow` runs with its own roles and workspaces and the Data server speaks to it as
    /// each person (proposal 0013). Not set: the earlier gateway, with names made unique by a prefix.
    pub mlflow_door_key: Option<SecretRef>,
    /// The passphrase `MLflow` encrypts the AI gateway's provider keys with (`LOAMZ_DATA_GATEWAY_KEK_REF`, the same value `MLflow` is started with as
    /// `MLFLOW_CRYPTO_KEK_PASSPHRASE`). Without it the gateway refuses to store a key: `MLflow` would use its published development passphrase.
    pub gateway_kek: Option<SecretRef>,
    /// Superset (proposal 0019): its address (`LOAMZ_DATA_SUPERSET_URL`, reached only from this server), the address Superset reaches this server at
    /// (`LOAMZ_DATA_SUPERSET_DATA_URL`) and the key the door signs people's identity with (`LOAMZ_DATA_SUPERSET_KEY_REF`, the file Superset verifies with).
    pub superset_url: Option<String>,
    pub superset_data_url: Option<String>,
    /// The mail server notifications go through, a secret because it holds a password (`LOAMZ_DATA_SMTP_URL_REF`): `smtps://user:pass@host`,
    /// or `smtp://user:pass@host:587?tls=required`. And who they are from (`LOAMZ_DATA_SMTP_FROM`). Without them there is no email.
    pub smtp_url: Option<SecretRef>,
    pub smtp_from: Option<String>,
    pub superset_key: Option<SecretRef>,
    /// Airflow (proposal 0014): its address (`LOAMZ_DATA_AIRFLOW_URL`, reached only from this server), the folder its pipeline files are written to
    /// (`LOAMZ_DATA_AIRFLOW_DAGS_DIR`), the key that signs people's Airflow session (`LOAMZ_DATA_AIRFLOW_KEY_REF`, the `[api_auth] jwt_secret`
    /// it verifies with) and the key Airflow's operator asks for steps with (`LOAMZ_DATA_AIRFLOW_STEP_KEY_REF`). Without them there are no pipelines.
    pub airflow_url: Option<String>,
    pub airflow_dags_dir: Option<PathBuf>,
    pub airflow_key: Option<SecretRef>,
    pub airflow_step_key: Option<SecretRef>,
    /// Where the secrets are: `OpenBao`, and how this server logs in to it. Needed when any setting names a secret.
    pub openbao: Option<OpenBaoSettings>,
}

/// Where `OpenBao` is and how the server logs in. The login is the one secret that is a mounted file, not a reference.
#[derive(Clone, Debug)]
pub struct OpenBaoSettings {
    pub addr: String,
    pub mount: String,
    pub login: LoginSettings,
}

#[derive(Clone, Debug)]
pub enum LoginSettings {
    /// A file holding a token (development).
    Token { file: PathBuf },
    /// An `AppRole`: its id, and a file holding its secret id (a systemd credential, say).
    AppRole {
        role_id: String,
        secret_id_file: PathBuf,
    },
}

/// The secrets the settings name, read once from the vault at start and kept in memory. There is no `Debug`: it must not be
/// printed by accident.
#[derive(Default)]
pub struct Secrets {
    pub bucket_key_id: Option<String>,
    pub bucket_secret: Option<String>,
    /// R2's management token.
    pub bucket_issuer_token: Option<String>,
    pub serverless_token: Option<String>,
    pub directory_secret: Option<String>,
    pub metrics_token: Option<String>,
    pub mlflow_door_key: Option<String>,
    pub airflow_key: Option<String>,
    pub airflow_step_key: Option<String>,
    pub gateway_kek: Option<String>,
    pub superset_key: Option<String>,
    pub smtp_url: Option<String>,
}

/// The git hosts people may save a sign-in for, from the environment.
fn git_hosts() -> Vec<String> {
    var("LOAMZ_DATA_GIT_HOSTS")
        .unwrap_or_else(|| "github.com,gitlab.com,bitbucket.org".into())
        .split(',')
        .map(|h| h.trim().to_ascii_lowercase())
        .filter(|h| !h.is_empty())
        .collect()
}

/// The editor image and where its editors reach the API and the console, from the environment.
fn ide_image() -> Option<(String, String, String)> {
    var("LOAMZ_DATA_IDE_IMAGE").map(|image| {
        (
            image,
            var("LOAMZ_DATA_IDE_API_URL")
                .unwrap_or_else(|| "http://host.docker.internal:8020".to_owned()),
            var("LOAMZ_DATA_IDE_CONSOLE_URL").unwrap_or_else(|| "http://localhost:5180".to_owned()),
        )
    })
}

impl Settings {
    /// The vault, if the settings say where it is.
    ///
    /// # Errors
    /// The login file cannot be read.
    pub fn vault(&self) -> Result<Option<Arc<dyn SecretStore>>, String> {
        let Some(b) = &self.openbao else {
            return Ok(None);
        };
        let read = |p: &PathBuf| {
            std::fs::read_to_string(p)
                .map(|v| v.trim().to_owned())
                .map_err(|e| format!("cannot read {}: {e}", p.display()))
        };
        let login = match &b.login {
            LoginSettings::Token { file } => Login::Token(read(file)?),
            LoginSettings::AppRole {
                role_id,
                secret_id_file,
            } => Login::AppRole {
                role_id: role_id.clone(),
                secret_id: read(secret_id_file)?,
            },
        };
        Ok(Some(Arc::new(OpenBao::new(&b.addr, &b.mount, login)?)))
    }

    /// Reads every secret the settings name, once.
    ///
    /// # Errors
    /// A secret is named but there is no vault, or the vault does not have it.
    pub async fn resolve(&self, vault: Option<&dyn SecretStore>) -> Result<Secrets, String> {
        let mut out = Secrets::default();
        if let Storage::Bucket {
            key_id,
            secret,
            vending,
            ..
        } = &self.storage
        {
            out.bucket_key_id = Some(fetch(vault, key_id).await?);
            out.bucket_secret = Some(fetch(vault, secret).await?);
            if let Some(Vending::R2 { token }) = vending {
                out.bucket_issuer_token = Some(fetch(vault, token).await?);
            }
        }
        if let Some(r) = &self.serverless_token {
            let t = fetch(vault, r).await?;
            if t.len() < 32 {
                return Err("the serverless token must be at least 32 characters".into());
            }
            out.serverless_token = Some(t);
        }
        if let Some(r) = &self.directory_secret {
            out.directory_secret = Some(fetch(vault, r).await?);
        }
        if let Some(r) = &self.metrics_token {
            let t = fetch(vault, r).await?;
            if t.len() < 32 {
                return Err("the metrics token must be at least 32 characters".into());
            }
            out.metrics_token = Some(t);
        }
        if let Some(r) = &self.mlflow_door_key {
            let k = fetch(vault, r).await?;
            if k.len() < 32 {
                return Err("the MLflow door key must be at least 32 characters".into());
            }
            out.mlflow_door_key = Some(k);
        }
        if let Some(r) = &self.superset_key {
            let k = fetch(vault, r).await?;
            if k.len() < 32 {
                return Err("the Superset door key must be at least 32 characters".into());
            }
            out.superset_key = Some(k);
        }
        if let Some(r) = &self.smtp_url {
            let url = fetch(vault, r).await?;
            if !valid_smtp_url(url.trim()) {
                return Err("the mail server must be smtps://…, or smtp://…?tls=required (plain only on this machine)".into());
            }
            out.smtp_url = Some(url.trim().to_owned());
        }
        if let Some(r) = &self.gateway_kek {
            let k = fetch(vault, r).await?;
            if k.len() < 32 {
                return Err(
                    "the gateway key-encryption passphrase must be at least 32 characters".into(),
                );
            }
            out.gateway_kek = Some(k);
        }
        for (reference, slot, name) in [
            (&self.airflow_key, &mut out.airflow_key, "Airflow key"),
            (
                &self.airflow_step_key,
                &mut out.airflow_step_key,
                "Airflow step key",
            ),
        ] {
            if let Some(r) = reference {
                let k = fetch(vault, r).await?;
                if k.len() < 64 {
                    return Err(format!("the {name} must be at least 64 characters"));
                }
                *slot = Some(k);
            }
        }
        Ok(out)
    }

    /// The directory of people, if its secret is given.
    ///
    /// # Errors
    /// The issuer is not a Keycloak realm.
    pub fn directory(&self, secrets: &Secrets) -> Result<Option<Arc<dyn Directory>>, String> {
        let Some(secret) = &secrets.directory_secret else {
            return Ok(None);
        };
        Ok(Some(Arc::new(Keycloak::new(
            &self.issuer,
            &self.directory_client,
            secret.trim(),
        )?)))
    }
}

/// Where data bytes live: a bucket (Cloudflare R2 or any S3, so remote machines can query it) or a folder.
#[derive(Clone, Debug)]
pub enum Storage {
    Folder(PathBuf),
    /// The two secrets are references into the vault, never values.
    Bucket {
        endpoint: String,
        name: String,
        key_id: SecretRef,
        secret: SecretRef,
        /// How other machines are given short-lived access; without it, no machine but this server reads the bucket.
        vending: Option<Vending>,
    },
}

/// How a bucket gives out short-lived credentials limited to some folders.
#[derive(Clone, Debug)]
pub enum Vending {
    /// Cloudflare R2's own API, with a management token kept in the vault.
    R2 { token: SecretRef },
    /// STS `AssumeRole` with a session policy (`RustFS`, S3). `endpoint` is where STS answers: for `RustFS`, its S3 address.
    Sts {
        endpoint: String,
        region: String,
        role_arn: Option<String>,
    },
}

impl Storage {
    /// The issuer of short-lived folder credentials, if this storage can have one.
    ///
    /// # Errors
    /// The settings do not fit the store.
    pub fn issuer(&self, secrets: &Secrets) -> Result<Option<Arc<dyn Issuer>>, String> {
        let Self::Bucket {
            endpoint,
            name,
            vending: Some(vending),
            ..
        } = self
        else {
            return Ok(None);
        };
        let missing = || "a secret the bucket needs was not read".to_owned();
        let key_id = secrets.bucket_key_id.as_deref().ok_or_else(missing)?;
        Ok(Some(match vending {
            Vending::R2 { .. } => Arc::new(
                R2Issuer::new(
                    endpoint,
                    name,
                    key_id,
                    secrets.bucket_issuer_token.as_deref().ok_or_else(missing)?,
                )
                .map_err(|e| e.to_string())?,
            ),
            Vending::Sts {
                endpoint,
                region,
                role_arn,
            } => Arc::new(
                StsIssuer::new(
                    endpoint,
                    region,
                    name,
                    key_id,
                    secrets.bucket_secret.as_deref().ok_or_else(missing)?,
                    role_arn.as_deref(),
                )
                .map_err(|e| e.to_string())?,
            ),
        }))
    }

    /// # Errors
    /// The bucket settings are not usable.
    pub fn open(&self, secrets: &Secrets) -> Result<Store, String> {
        match self {
            Self::Folder(dir) => Ok(Store::folder(dir)),
            Self::Bucket { endpoint, name, .. } => {
                let missing = || "a secret the bucket needs was not read".to_owned();
                Store::bucket(&Bucket {
                    endpoint: endpoint.clone(),
                    name: name.clone(),
                    key_id: secrets.bucket_key_id.clone().ok_or_else(missing)?,
                    secret: secrets.bucket_secret.clone().ok_or_else(missing)?,
                })
                .map_err(|e| e.to_string())
            }
        }
    }
}

/// Reads one secret from the vault.
async fn fetch(vault: Option<&dyn SecretStore>, r: &SecretRef) -> Result<String, String> {
    match vault {
        Some(v) => v.get(r).await,
        None => Err(format!(
            "{r} is a secret but there is no vault: set LOAMZ_DATA_OPENBAO_ADDR"
        )),
    }
}

/// A setting that names a secret, if it is set.
fn reference(name: &str) -> Result<Option<SecretRef>, String> {
    var(name)
        .map(|v| v.parse().map_err(|e| format!("{name}: {e}")))
        .transpose()
}

/// How the bucket gives out short-lived credentials: R2's token, or an STS endpoint. At most one.
fn vending() -> Result<Option<Vending>, String> {
    match (
        reference("LOAMZ_DATA_BUCKET_ISSUER_TOKEN_REF")?,
        var("LOAMZ_DATA_BUCKET_STS_ENDPOINT"),
    ) {
        (Some(token), None) => Ok(Some(Vending::R2 { token })),
        (None, Some(endpoint)) => Ok(Some(Vending::Sts {
            endpoint,
            region: var("LOAMZ_DATA_BUCKET_STS_REGION").unwrap_or_else(|| "us-east-1".into()),
            role_arn: var("LOAMZ_DATA_BUCKET_STS_ROLE_ARN"),
        })),
        (None, None) => Ok(None),
        (Some(_), Some(_)) => Err(
            "set one of LOAMZ_DATA_BUCKET_ISSUER_TOKEN_REF (R2) or LOAMZ_DATA_BUCKET_STS_ENDPOINT (STS), not both".into(),
        ),
    }
}

/// Where `OpenBao` is, and how the server logs in: a token file, or an `AppRole`.
fn openbao() -> Result<Option<OpenBaoSettings>, String> {
    let Some(addr) = var("LOAMZ_DATA_OPENBAO_ADDR") else {
        return Ok(None);
    };
    if !valid_issuer(&addr) {
        return Err(
            "LOAMZ_DATA_OPENBAO_ADDR must be an https URL, or an http URL on localhost".into(),
        );
    }
    let login = match (
        var("LOAMZ_DATA_OPENBAO_TOKEN_FILE"),
        var("LOAMZ_DATA_OPENBAO_ROLE_ID"),
        var("LOAMZ_DATA_OPENBAO_SECRET_ID_FILE"),
    ) {
        (Some(file), None, None) => LoginSettings::Token { file: file.into() },
        (None, Some(role_id), Some(file)) => LoginSettings::AppRole {
            role_id,
            secret_id_file: file.into(),
        },
        _ => {
            return Err("set LOAMZ_DATA_OPENBAO_TOKEN_FILE, or LOAMZ_DATA_OPENBAO_ROLE_ID with LOAMZ_DATA_OPENBAO_SECRET_ID_FILE".into());
        }
    };
    Ok(Some(OpenBaoSettings {
        addr,
        mount: var("LOAMZ_DATA_OPENBAO_MOUNT").unwrap_or_else(|| "secret".into()),
        login,
    }))
}

fn var(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|v| !v.trim().is_empty())
}

/// HTTP is allowed only for an exact local development host, never a look-alike hostname.
#[must_use]
pub fn valid_issuer(value: &str) -> bool {
    let Ok(url) = reqwest::Url::parse(value) else {
        return false;
    };
    if !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return false;
    }
    matches!(
        (url.scheme(), url.host_str()),
        ("https", Some(_)) | ("http", Some("localhost" | "127.0.0.1" | "[::1]"))
    )
}

/// Mail is encrypted or it is not sent: implicit TLS, or STARTTLS that must succeed. Plain text only to this machine itself.
#[must_use]
pub fn valid_smtp_url(value: &str) -> bool {
    let Ok(url) = reqwest::Url::parse(value) else {
        return false;
    };
    if url.fragment().is_some() {
        return false;
    }
    matches!(
        (url.scheme(), url.host_str(), url.query()),
        ("smtps", Some(_), None)
            | ("smtp", Some(_), Some("tls=required"))
            | ("smtp", Some("localhost" | "127.0.0.1" | "[::1]"), None)
    )
}

impl Settings {
    /// # Errors
    /// A required setting is missing or malformed.
    #[allow(clippy::too_many_lines)]
    pub fn from_env() -> Result<Self, String> {
        let need = |name: &str| var(name).ok_or_else(|| format!("{name} is not set"));
        let issuer = need("LOAMZ_DATA_OIDC_ISSUER")?;
        if !valid_issuer(&issuer) {
            return Err(
                "LOAMZ_DATA_OIDC_ISSUER must be an https URL, or an http URL on localhost".into(),
            );
        }
        let max_mb = match var("LOAMZ_DATA_MAX_UPLOAD_MB") {
            Some(v) => v
                .parse::<u64>()
                .map_err(|_| "LOAMZ_DATA_MAX_UPLOAD_MB is not a number")?,
            None => 1024,
        };
        let max_active_runs = var("LOAMZ_DATA_MAX_ACTIVE_RUNS")
            .map_or(Ok(32), |v| v.parse::<i64>())
            .map_err(|_| "LOAMZ_DATA_MAX_ACTIVE_RUNS must be a positive integer")?;
        if max_active_runs < 1 {
            return Err("LOAMZ_DATA_MAX_ACTIVE_RUNS must be a positive integer".into());
        }
        let max_json_mb = var("LOAMZ_DATA_MAX_JSON_BODY_MB")
            .map_or(Ok(1_u64), |v| v.parse::<u64>())
            .map_err(|_| "LOAMZ_DATA_MAX_JSON_BODY_MB must be a positive integer")?;
        let rate_limit_per_minute = var("LOAMZ_DATA_RATE_LIMIT_PER_MINUTE")
            .map_or(Ok(120_u32), |v| v.parse::<u32>())
            .map_err(|_| "LOAMZ_DATA_RATE_LIMIT_PER_MINUTE must be a positive integer")?;
        let rate_limit_burst = var("LOAMZ_DATA_RATE_LIMIT_BURST")
            .map_or(Ok(30_u32), |v| v.parse::<u32>())
            .map_err(|_| "LOAMZ_DATA_RATE_LIMIT_BURST must be a positive integer")?;
        if max_json_mb == 0 || rate_limit_per_minute == 0 || rate_limit_burst == 0 {
            return Err("request limits must be positive integers".into());
        }
        Ok(Self {
            listen: var("LOAMZ_DATA_LISTEN")
                .unwrap_or_else(|| "127.0.0.1:8020".into())
                .parse()
                .map_err(|_| "LOAMZ_DATA_LISTEN is not an address like 127.0.0.1:8020")?,
            database_url: need("LOAMZ_DATA_DATABASE_URL")?,
            storage: match (var("LOAMZ_DATA_STORES_DIR"), var("LOAMZ_DATA_BUCKET")) {
                (Some(dir), None) => Storage::Folder(dir.into()),
                (None, Some(name)) => Storage::Bucket {
                    endpoint: need("LOAMZ_DATA_BUCKET_ENDPOINT")?,
                    name,
                    key_id: need("LOAMZ_DATA_BUCKET_KEY_ID_REF")?
                        .parse()
                        .map_err(|e| format!("LOAMZ_DATA_BUCKET_KEY_ID_REF: {e}"))?,
                    secret: need("LOAMZ_DATA_BUCKET_SECRET_REF")?
                        .parse()
                        .map_err(|e| format!("LOAMZ_DATA_BUCKET_SECRET_REF: {e}"))?,
                    vending: vending()?,
                },
                _ => {
                    return Err(
                        "set exactly one of LOAMZ_DATA_STORES_DIR (a folder) or LOAMZ_DATA_BUCKET (a bucket)"
                            .into(),
                    );
                }
            },
            issuer,
            storage_allow_private: var("LOAMZ_DATA_STORAGE_ALLOW_PRIVATE").as_deref()
                == Some("true"),
            storage_tls_proxy: var("LOAMZ_DATA_STORAGE_TLS_PROXY")
                .map(|v| v.parse())
                .transpose()
                .map_err(|_| "LOAMZ_DATA_STORAGE_TLS_PROXY must be an IP address")?,
            storage_allow_http_dev: var("LOAMZ_DATA_STORAGE_ALLOW_HTTP_DEV").as_deref()
                == Some("true"),
            max_upload_bytes: max_mb.saturating_mul(1024 * 1024),
            max_json_body_bytes: usize::try_from(max_json_mb.saturating_mul(1024 * 1024))
                .unwrap_or(usize::MAX),
            rate_limit_per_minute,
            rate_limit_burst,
            max_active_runs,
            web_dir: var("LOAMZ_DATA_WEB_DIR").map(Into::into),
            serverless_token: reference("LOAMZ_DATA_SERVERLESS_TOKEN_REF")?,
            serverless_endpoint: var("LOAMZ_DATA_SERVERLESS_ENDPOINT"),
            mlflow_url: var("LOAMZ_DATA_MLFLOW_URL"),
            ide_upstream: var("LOAMZ_DATA_IDE_UPSTREAM"),
            ide_image: ide_image(),
            git_hosts: git_hosts(),
            ide_idle_minutes: var("LOAMZ_DATA_IDE_IDLE_MINUTES")
                .and_then(|v| v.parse().ok())
                .unwrap_or(30),
            directory_client: var("LOAMZ_DATA_DIRECTORY_CLIENT")
                .unwrap_or_else(|| "loamz-data-directory".into()),
            directory_secret: reference("LOAMZ_DATA_DIRECTORY_SECRET_REF")?,
            metrics_token: reference("LOAMZ_DATA_METRICS_TOKEN_REF")?,
            mlflow_door_key: reference("LOAMZ_DATA_MLFLOW_DOOR_KEY_REF")?,
            gateway_kek: reference("LOAMZ_DATA_GATEWAY_KEK_REF")?,
            superset_url: var("LOAMZ_DATA_SUPERSET_URL"),
            superset_data_url: var("LOAMZ_DATA_SUPERSET_DATA_URL"),
            smtp_url: reference("LOAMZ_DATA_SMTP_URL_REF")?,
            smtp_from: var("LOAMZ_DATA_SMTP_FROM"),
            superset_key: reference("LOAMZ_DATA_SUPERSET_KEY_REF")?,
            airflow_url: var("LOAMZ_DATA_AIRFLOW_URL"),
            airflow_dags_dir: var("LOAMZ_DATA_AIRFLOW_DAGS_DIR").map(Into::into),
            airflow_key: reference("LOAMZ_DATA_AIRFLOW_KEY_REF")?,
            airflow_step_key: reference("LOAMZ_DATA_AIRFLOW_STEP_KEY_REF")?,
            openbao: openbao()?,
            agent_clients: var("LOAMZ_DATA_AGENT_CLIENTS")
                .map(|v| {
                    v.split(',')
                        .map(|s| s.trim().to_owned())
                        .filter(|s| !s.is_empty())
                        .collect()
                })
                .unwrap_or_default(),
        })
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::{valid_issuer, valid_smtp_url};

    #[test]
    fn mail_is_encrypted_unless_it_stays_on_this_machine() {
        for good in [
            "smtps://u:p@mail.example.com",
            "smtp://u:p@mail.example.com:587?tls=required",
            "smtp://127.0.0.1:2525",
        ] {
            assert!(valid_smtp_url(good), "{good}");
        }
        for bad in [
            "smtp://u:p@mail.example.com",
            "smtp://u:p@mail.example.com?tls=opportunistic",
            "smtp://u:p@mail.example.com?tls=none",
            "smtps://u:p@mail.example.com?tls=none",
            "smtp://localhost.example.com",
            "http://mail.example.com",
            "not a url",
        ] {
            assert!(!valid_smtp_url(bad), "{bad}");
        }
    }

    #[test]
    fn http_issuers_are_restricted_to_exact_local_hosts() {
        for value in [
            "https://identity.example/realms/loamz",
            "http://localhost:8082/realms/loamz",
            "http://127.0.0.1:8082/realms/loamz",
            "http://[::1]:8082/realms/loamz",
        ] {
            assert!(valid_issuer(value), "{value}");
        }
        for value in [
            "http://localhost.evil.example/realm",
            "http://127.0.0.1.evil.example/realm",
            "http://localhost@evil.example/realm",
            "https://user@example.com/realm",
            "https://example.com/realm?x=1",
            "https://example.com/realm#x",
            "https://",
        ] {
            assert!(!valid_issuer(value), "{value}");
        }
    }
}

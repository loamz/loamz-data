use std::sync::Arc;

use loamz_lake::sql::Db;
use tokio::sync::Mutex;

use super::{
    auth::Verifier,
    directory::Directory,
    editors::{DockerCli, EditorHost, Fixed},
    secrets::SecretStore,
    settings::{Secrets, Settings},
};

pub struct App {
    pub db: Db,
    /// The bytes of volumes and tables: one prefix per securable, in this installation's own store or on a customer's location.
    pub places: super::places::Places,
    pub verifier: Verifier,
    /// Where the secrets are, for the settings people make while it runs (a storage credential names its secrets). None: no vault.
    pub vault: Option<Arc<dyn SecretStore>>,
    pub metrics: crate::metrics::Metrics,
    /// The bearer token a monitoring system scrapes `/metrics` with, from the vault. None: there is no such route.
    pub metrics_token: Option<String>,
    /// The key the door signs identity with for `MLflow`'s own access control. None: `MLflow` is spoken to as before (proposal 0013).
    pub mlflow_door_key: Option<String>,
    /// Airflow: the key that signs a person's session there, and the one its operator asks for steps with. None: no pipelines (proposal 0014).
    /// Set when `MLflow` was given a real key-encryption passphrase for provider keys (the gateway stores none without it).
    pub gateway_kek: Option<String>,
    /// Superset behind the door: where it is (loopback), where it reaches this server, and the key identity is signed with. None: no dashboards.
    pub superset_url: Option<String>,
    pub superset_data_url: Option<String>,
    /// The mail server (its address holds a password) and who notifications are from. None: there is no email.
    pub mail: Option<(String, String)>,
    pub superset_key: Option<String>,
    pub airflow_key: Option<String>,
    pub airflow_step_key: Option<String>,
    /// Where Airflow is (loopback) and the folder its pipeline files go to.
    pub airflow_url: Option<String>,
    pub airflow_dags_dir: Option<std::path::PathBuf>,
    /// The directory of people and organizations, where the installation's admin creates them. None: it is not connected.
    pub directory: Option<Arc<dyn Directory>>,
    /// The models the server calls as a person (embeddings and graphs of a knowledge base); the AI gateway's, attached at start.
    pub models: Option<Arc<dyn super::models::Models>>,
    /// Where people's code editors run (proposal 0010). None: the Workspace says the editor is not set up.
    pub editors: Option<Arc<dyn EditorHost>>,
    /// How people are shown (name and email), asked of the directory at most once in a few minutes. `None` is remembered too.
    pub profiles: std::sync::Mutex<
        std::collections::HashMap<String, (std::time::Instant, Option<super::directory::Profile>)>,
    >,
    /// Table metadata files, which never change once written: read from the bucket once.
    pub metadata_cache: std::sync::Mutex<super::cache::BoundedCache>,
    /// Short-lived storage credentials already issued, by the folders and the access they open, while they still last nearly as long as wanted:
    /// the same table read twice in a row does not ask the store twice. Nothing here is per person; authorization comes first.
    pub credential_cache: std::sync::Mutex<
        std::collections::HashMap<String, (loamz_lake::grants::Credentials, std::time::Instant)>,
    >,
    /// Wakes the serverless worker the moment a statement is queued, instead of when it next looks.
    pub queued: tokio::sync::Notify,
    /// Wakes whoever is waiting for a run to end the moment it does, instead of when they next look.
    pub finished: tokio::sync::Notify,
    /// One pooled connection to the serverless endpoints, so a statement does not pay for a new TLS handshake each time.
    pub serverless_http: reqwest::Client,
    /// Where the upstream `MLflow` server is (loopback), reached only by the AI gateway. None: the gateway answers that `MLflow` is not set up.
    pub mlflow_url: Option<String>,
    pub storage_allow_private: bool,
    pub storage_tls_proxy: Option<std::net::IpAddr>,
    pub storage_allow_http_dev: bool,
    pub git_hosts: Vec<String>,
    pub max_upload: u64,
    pub max_json_body_bytes: usize,
    pub max_active_runs: i64,
    pub rate_limiter: super::rate_limit::RateLimiter,
    /// The bearer token serverless endpoints accept, read from a mounted file. None: serverless compute is off.
    pub serverless_token: Option<String>,
    /// Where the serverless SQL endpoint is (https); with the token, it makes serverless compute creatable.
    pub serverless_endpoint: Option<String>,
    /// One writer per organization's audit chain at a time within this process. A change and its audit entry are written in
    /// one database transaction; the chain's primary key refuses a second server writing the same entry.
    pub write: Mutex<()>,
}

pub type Shared = Arc<App>;

impl App {
    /// # Errors
    /// The storage cannot be opened.
    pub fn new(settings: &Settings, secrets: &Secrets, db: Db) -> Result<Self, String> {
        Ok(Self {
            db,
            places: super::places::Places::new(
                settings.storage.open(secrets)?,
                settings.storage.issuer(secrets)?,
            ),
            verifier: Verifier::new(&settings.issuer)
                .with_agent_clients(settings.agent_clients.clone()),
            vault: None,
            metrics: crate::metrics::Metrics::default(),
            metrics_token: secrets.metrics_token.clone(),
            mlflow_door_key: secrets.mlflow_door_key.clone(),
            gateway_kek: secrets.gateway_kek.clone(),
            superset_url: settings.superset_url.clone(),
            superset_data_url: settings.superset_data_url.clone(),
            mail: match (&secrets.smtp_url, &settings.smtp_from) {
                (Some(url), Some(from)) => Some((url.clone(), from.clone())),
                (Some(_), None) => return Err("set LOAMZ_DATA_SMTP_FROM: who mail is from".into()),
                (None, _) => None,
            },
            superset_key: secrets.superset_key.clone(),
            airflow_key: secrets.airflow_key.clone(),
            airflow_step_key: secrets.airflow_step_key.clone(),
            airflow_url: settings.airflow_url.clone(),
            airflow_dags_dir: settings.airflow_dags_dir.clone(),
            directory: settings.directory(secrets)?,
            models: None,
            editors: match (&settings.ide_image, settings.ide_upstream.as_deref()) {
                (Some((image, api, console)), _) => {
                    Some(Arc::new(DockerCli::new(image, api, console)) as Arc<dyn EditorHost>)
                }
                (None, Some(u)) => Some(Arc::new(Fixed::new(u)) as Arc<dyn EditorHost>),
                (None, None) => None,
            },
            profiles: std::sync::Mutex::default(),
            metadata_cache: std::sync::Mutex::new(super::cache::BoundedCache::new(64 << 20)),
            credential_cache: std::sync::Mutex::default(),
            queued: tokio::sync::Notify::new(),
            finished: tokio::sync::Notify::new(),
            serverless_http: reqwest::Client::builder()
                .pool_idle_timeout(std::time::Duration::from_secs(90))
                .build()
                .unwrap_or_default(),
            mlflow_url: settings.mlflow_url.clone(),
            storage_allow_private: settings.storage_allow_private,
            storage_tls_proxy: settings.storage_tls_proxy,
            storage_allow_http_dev: settings.storage_allow_http_dev,
            git_hosts: settings.git_hosts.clone(),
            max_upload: settings.max_upload_bytes,
            max_json_body_bytes: settings.max_json_body_bytes,
            max_active_runs: settings.max_active_runs,
            rate_limiter: super::rate_limit::RateLimiter::new(
                settings.rate_limit_per_minute,
                settings.rate_limit_burst,
            ),
            serverless_token: secrets.serverless_token.clone(),
            serverless_endpoint: settings.serverless_endpoint.clone(),
            write: Mutex::new(()),
        })
    }
}

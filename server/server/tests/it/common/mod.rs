//! A whole server in the test process: a real database, a real folder for stores, real signed tokens, and requests sent
//! straight to the router (no network). The verifier is given the test key in code; there is no other way to give it keys.

#![allow(dead_code, clippy::unwrap_used, clippy::expect_used)]

use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{Arc, Mutex, OnceLock},
};

use async_trait::async_trait;
use aws_lc_rs::{
    encoding::{AsDer, Pkcs8V1Der},
    rsa::{KeyPair, KeySize},
    signature::KeyPair as _,
};
use axum::{
    Router,
    body::Body,
    http::{Request, header},
};
use base64::{
    Engine,
    engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD},
};
use http_body_util::BodyExt;
use jsonwebtoken::{Algorithm, EncodingKey, Header, encode};
use loamz_data_server::{
    MIGRATIONS,
    kernel::{
        directory::{Directory, NewPerson, Person},
        editors::{Editor, EditorHost, State as EditorState},
        error::Result as KernelResult,
        new_id,
        secrets::{SecretRef, SecretStore},
        settings::{Secrets, Settings, Storage},
        state::{App, Shared},
    },
    router, shared,
};
use loamz_lake::sql::Db;
use serde_json::{Value, json};
use tower::ServiceExt;

pub mod fake_mlflow;

pub const ISSUER: &str = "http://keycloak.test/realms/loamz";
pub const ACME: &str = "acme";
pub const RIVAL: &str = "rival";

struct Keys {
    pem: String,
    jwks: String,
    /// A second key the server does not trust, to make forged tokens.
    other_pem: String,
}

fn pem(key: &KeyPair) -> String {
    let der = AsDer::<Pkcs8V1Der>::as_der(key).expect("der");
    format!(
        "-----BEGIN PRIVATE KEY-----\n{}\n-----END PRIVATE KEY-----\n", // pragma: allowlist secret (a format string; the key is made at run time)
        STANDARD.encode(der.as_ref())
    )
}

fn keys() -> &'static Keys {
    static KEYS: OnceLock<Keys> = OnceLock::new();
    KEYS.get_or_init(|| {
        let key = KeyPair::generate(KeySize::Rsa2048).expect("key");
        let other = KeyPair::generate(KeySize::Rsa2048).expect("key");
        let public = key.public_key();
        let jwks = json!({"keys": [{
            "kid": "k1", "kty": "RSA", "use": "sig", "alg": "RS256",
            "n": URL_SAFE_NO_PAD.encode(public.modulus().big_endian_without_leading_zero()),
            "e": URL_SAFE_NO_PAD.encode(public.exponent().big_endian_without_leading_zero()),
        }]});
        Keys {
            pem: pem(&key),
            other_pem: pem(&other),
            jwks: jwks.to_string(),
        }
    })
}

/// Who a token says it is.
#[derive(Clone, PartialEq, Eq, Hash)]
pub struct Who {
    pub sub: String,
    pub orgs: Vec<(String, String)>,
    pub groups: Vec<String>,
    pub roles: Vec<String>,
    pub acting: Option<String>,
    pub client: Option<String>,
}

/// A person with no organization.
pub fn person(sub: &str) -> Who {
    Who {
        sub: sub.into(),
        orgs: vec![],
        groups: vec![],
        roles: vec![],
        acting: None,
        client: None,
    }
}

/// A member of the organization `acme`.
pub fn member(sub: &str) -> Who {
    Who {
        orgs: vec![(ACME.into(), "acme".into())],
        ..person(sub)
    }
}

impl Who {
    pub fn in_group(mut self, g: &str) -> Self {
        self.groups.push(g.into());
        self
    }

    pub fn with_role(mut self, r: &str) -> Self {
        self.roles.push(r.into());
        self
    }

    pub fn also_in(mut self, id: &str, alias: &str) -> Self {
        self.orgs.push((id.into(), alias.into()));
        self
    }

    /// The person's token was issued to this client (an exchange for an agent), not to the web app.
    pub fn via_client(mut self, client: &str) -> Self {
        self.client = Some(client.into());
        self
    }

    pub fn acting_as(mut self, agent: &str) -> Self {
        self.acting = Some(agent.into());
        self
    }

    pub fn id(&self) -> String {
        format!("user:{}", self.sub)
    }
}

fn mint_with(who: &Who, pem: &str, audience: &str, issuer: &str) -> String {
    let mut claims = json!({
        "sub": who.sub, "iss": issuer, "aud": audience, "azp": who.client.as_deref().unwrap_or("loamz-data"),
        "exp": loamz_data_server::kernel::now_ms() / 1000 + 3600,
        "name": who.sub, "email": format!("{}@example.test", who.sub),
        "groups": who.groups,
        "resource_access": {"loamz-data": {"roles": who.roles}},
    });
    if !who.orgs.is_empty() {
        claims["organization"] = Value::Object(
            who.orgs
                .iter()
                .map(|(id, alias)| (alias.clone(), json!({"id": id})))
                .collect(),
        );
    }
    if let Some(agent) = &who.acting {
        claims["act"] = json!({"sub": agent});
    }
    let mut header = Header::new(Algorithm::RS256);
    header.kid = Some("k1".into());
    encode(
        &header,
        &claims,
        &EncodingKey::from_rsa_pem(pem.as_bytes()).unwrap(),
    )
    .unwrap()
}

pub fn token(who: &Who) -> String {
    // The suite runs for at most two minutes. Reuse the one-hour token only for exactly the same claims.
    static TOKENS: OnceLock<Mutex<HashMap<Who, String>>> = OnceLock::new();
    TOKENS
        .get_or_init(Mutex::default)
        .lock()
        .unwrap()
        .entry(who.clone())
        .or_insert_with(|| mint_with(who, &keys().pem, "loamz-data", ISSUER))
        .clone()
}

pub fn forged(who: &Who) -> String {
    mint_with(who, &keys().other_pem, "loamz-data", ISSUER)
}

pub fn wrong_audience(who: &Who) -> String {
    mint_with(who, &keys().pem, "someone-else", ISSUER)
}

pub fn wrong_issuer(who: &Who) -> String {
    mint_with(
        who,
        &keys().pem,
        "loamz-data",
        "http://evil.test/realms/loamz",
    )
}

pub struct Reply {
    pub status: u16,
    pub content_type: String,
    pub cache_control: String,
    pub etag: String,
    pub retry_after: Option<String>,
    pub headers: axum::http::HeaderMap,
    pub bytes: Vec<u8>,
}

impl Reply {
    /// One response header, or an empty string.
    pub fn header(&self, name: &str) -> String {
        self.headers
            .get(name)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("")
            .to_owned()
    }

    pub fn json(&self) -> Value {
        serde_json::from_slice(&self.bytes).unwrap_or(Value::Null)
    }

    pub fn text(&self) -> String {
        String::from_utf8_lossy(&self.bytes).into_owned()
    }
}

/// An issuer that counts how often it was asked, for the credential cache test.
#[derive(Default)]
pub struct CountingIssuer(pub std::sync::atomic::AtomicUsize);

#[async_trait]
impl loamz_lake::grants::Issuer for CountingIssuer {
    async fn issue(
        &self,
        _volumes: &[&str],
        _write: bool,
        _ttl: std::time::Duration,
    ) -> Result<loamz_lake::grants::Credentials, loamz_lake::files::FileError> {
        self.0.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        Ok(loamz_lake::grants::Credentials {
            key_id: "k".into(),
            secret: "s".into(),
            session_token: "t".into(),
        })
    }
}

/// A vault that holds a few secrets, so a test can name them without a real `OpenBao`.
#[derive(Default)]
pub struct FakeVault {
    versions: Mutex<HashMap<String, Vec<Option<Value>>>>,
    pub fail_write: std::sync::atomic::AtomicBool,
    pub fail_destroy: std::sync::atomic::AtomicBool,
}

#[async_trait]
impl SecretStore for FakeVault {
    async fn write_version(&self, path: &str, data: &Value) -> Result<i64, String> {
        if self.fail_write.load(std::sync::atomic::Ordering::SeqCst) {
            return Err("CANARY_UPSTREAM_SECRET".into());
        }
        let mut all = self.versions.lock().unwrap();
        let entries = all.entry(path.to_owned()).or_default();
        entries.push(Some(data.clone()));
        Ok(i64::try_from(entries.len()).unwrap())
    }
    async fn read_version(&self, path: &str, version: i64) -> Result<Value, String> {
        let index = version
            .checked_sub(1)
            .and_then(|v| usize::try_from(v).ok())
            .ok_or("missing")?;
        self.versions
            .lock()
            .unwrap()
            .get(path)
            .and_then(|v| v.get(index))
            .and_then(Clone::clone)
            .ok_or_else(|| "missing".into())
    }
    async fn destroy_versions(&self, path: &str, versions: &[i64]) -> Result<(), String> {
        if self.fail_destroy.load(std::sync::atomic::Ordering::SeqCst) {
            return Err("CANARY_UPSTREAM_SECRET".into());
        }
        let mut all = self.versions.lock().unwrap();
        if let Some(entries) = all.get_mut(path) {
            for version in versions {
                if let Some(index) = version.checked_sub(1).and_then(|v| usize::try_from(v).ok())
                    && let Some(entry) = entries.get_mut(index)
                {
                    *entry = None;
                }
            }
        }
        Ok(())
    }
    async fn destroy_path(&self, path: &str) -> Result<(), String> {
        if self.fail_destroy.load(std::sync::atomic::Ordering::SeqCst) {
            return Err("CANARY_UPSTREAM_SECRET".into());
        }
        self.versions.lock().unwrap().remove(path);
        Ok(())
    }
    async fn get(&self, r: &SecretRef) -> Result<String, String> {
        if r.key == "hook" {
            return Ok("https://example.com/hook".into());
        }
        if r.key == "insecure" {
            return Ok("http://example.com/hook".into());
        }
        if r.key == "private" {
            return Ok("https://127.0.0.1/hook".into());
        }
        if let Some(entry) = self
            .versions
            .lock()
            .unwrap()
            .get(&r.path)
            .and_then(|v| v.last())
            .and_then(|v| v.as_ref())
        {
            if let Some(val) = entry.get(&r.key).and_then(Value::as_str) {
                return Ok(val.to_owned());
            }
            if let Some(val) = entry.as_str() {
                return Ok(val.to_owned());
            }
        }
        match r.path.as_str() {
            "loamz-data/bucket" | "loamz-data/other" => Ok("a-secret".into()),
            _ => Err(format!("OpenBao has no secret {}", r.path)),
        }
    }
}

/// A directory of people kept in memory, so a test can see what was asked of it.
#[derive(Default)]
pub struct FakeDirectory {
    pub organizations: Mutex<Vec<String>>,
    pub people: Mutex<Vec<String>>,
    pub members: Mutex<Vec<(String, String)>>,
    pub groups: Mutex<HashMap<String, Vec<String>>>,
}

impl FakeDirectory {
    pub fn set_groups(&self, subject: &str, groups: &[&str]) {
        self.groups.lock().unwrap().insert(
            subject.to_owned(),
            groups.iter().map(|group| (*group).to_owned()).collect(),
        );
    }
}

#[async_trait]
impl Directory for FakeDirectory {
    async fn create_organization(&self, alias: &str) -> KernelResult<()> {
        let mut all = self.organizations.lock().unwrap();
        if !all.iter().any(|a| a == alias) {
            all.push(alias.into());
        }
        Ok(())
    }

    async fn ensure_person(&self, person: &NewPerson, _password: &str) -> KernelResult<Person> {
        let mut all = self.people.lock().unwrap();
        let created = !all.contains(&person.email);
        if created {
            all.push(person.email.clone());
        }
        Ok(Person {
            subject: format!("kc-{}", person.email),
            created,
        })
    }

    async fn add_member(&self, alias: &str, subject: &str) -> KernelResult<()> {
        let mut all = self.members.lock().unwrap();
        let pair = (alias.to_owned(), subject.to_owned());
        if !all.contains(&pair) {
            all.push(pair);
        }
        Ok(())
    }

    async fn profile(
        &self,
        subject: &str,
    ) -> KernelResult<Option<loamz_data_server::kernel::directory::Profile>> {
        Ok(Some(loamz_data_server::kernel::directory::Profile {
            name: format!("Person {subject}"),
            email: format!("{subject}@acme.test"),
        }))
    }

    async fn groups(&self, subject: &str) -> KernelResult<Vec<String>> {
        Ok(self
            .groups
            .lock()
            .unwrap()
            .get(subject)
            .cloned()
            .unwrap_or_default())
    }
}

/// Code editors kept in memory: what was asked of the host (with which token), and which are running.
#[derive(Default)]
pub struct FakeEditorHost {
    /// `(person, workspace, token)` for every `ensure`.
    pub ensured: Mutex<Vec<(String, String, String)>>,
    /// `(person, workspace)` for every `stop`.
    pub stopped: Mutex<Vec<(String, String)>>,
    running: Mutex<Vec<(String, String)>>,
    /// When set, `ensure` leaves the editor starting and `status` says it is not running yet.
    pub slow: Mutex<bool>,
    /// When set, `ensure` fails.
    pub broken: Mutex<bool>,
}

impl FakeEditorHost {
    /// The private address a person's editor has.
    pub fn upstream(person: &str) -> String {
        format!("ide-{person}:3000")
    }

    pub fn last_token(&self, person: &str) -> Option<String> {
        self.ensured
            .lock()
            .unwrap()
            .iter()
            .rev()
            .find(|(p, _, _)| p == person)
            .map(|(_, _, t)| t.clone())
    }
}

#[async_trait]
impl EditorHost for FakeEditorHost {
    async fn ensure(&self, person: &str, workspace: &str, token: &str) -> KernelResult<Editor> {
        self.ensured
            .lock()
            .unwrap()
            .push((person.into(), workspace.into(), token.into()));
        if *self.broken.lock().unwrap() {
            return Err(loamz_data_server::kernel::error::Error::Unavailable(
                "no room for another editor".into(),
            ));
        }
        if *self.slow.lock().unwrap() {
            return Ok(Editor {
                state: EditorState::Starting,
                upstream: Self::upstream(person),
            });
        }
        let key = (person.to_owned(), workspace.to_owned());
        let mut running = self.running.lock().unwrap();
        if !running.contains(&key) {
            running.push(key);
        }
        Ok(Editor {
            state: EditorState::Running,
            upstream: Self::upstream(person),
        })
    }

    async fn stop(&self, person: &str, workspace: &str) -> KernelResult<()> {
        self.stopped
            .lock()
            .unwrap()
            .push((person.into(), workspace.into()));
        self.running
            .lock()
            .unwrap()
            .retain(|(p, w)| !(p == person && w == workspace));
        Ok(())
    }

    async fn status(&self, person: &str, workspace: &str) -> KernelResult<Option<Editor>> {
        if *self.slow.lock().unwrap() {
            return Ok(None);
        }
        let on = self
            .running
            .lock()
            .unwrap()
            .iter()
            .any(|(p, w)| p == person && w == workspace);
        Ok(on.then(|| Editor {
            state: EditorState::Running,
            upstream: Self::upstream(person),
        }))
    }
}

#[derive(Clone)]
pub struct Server {
    pub mail: Arc<FakeMailServer>,
    pub app: Shared,
    pub directory: Arc<FakeDirectory>,
    pub editors: Arc<FakeEditorHost>,
    pub vault: Arc<FakeVault>,
    pub routes: Vec<(&'static str, String)>,
    router: Router,
    dir: PathBuf,
}

/// The key the test server's Airflow operator asks for steps with.
pub const STEP_KEY: &str = "stepkeystepkeystepkeystepkeystepkeystepkeystepkeystepkeystepkeystepkey";

struct TestRateLimit {
    per_minute: u32,
    burst: u32,
}

/// A short fingerprint of the migration, so a prepared database is thrown away when the schema changes.
fn schema_fingerprint() -> String {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    for m in MIGRATIONS.iter() {
        m.version.hash(&mut h);
        m.checksum.hash(&mut h);
    }
    format!("{:016x}", h.finish())
}

struct PostgresTemplate {
    base: String,
    name: String,
}

impl PostgresTemplate {
    fn url(&self, name: &str) -> String {
        let (path, options) = self.base.split_once('?').unwrap_or((&self.base, ""));
        let (head, _) = path.rsplit_once('/').unwrap();
        if options.is_empty() {
            format!("{head}/{name}")
        } else {
            format!("{head}/{name}?{options}")
        }
    }
}

async fn prepare_postgres() -> PostgresTemplate {
    let template = PostgresTemplate {
        base: std::env::var("LOAMZ_TEST_POSTGRES_URL")
            .expect("set LOAMZ_TEST_POSTGRES_URL to run the Postgres tests"),
        name: format!("t_tpl_v2_{}", schema_fingerprint()),
    };
    let admin = Db::connect(&template.base).await.unwrap();
    // One initializer across processes. The template name is published only after migration.
    let mut conn = admin.pool().acquire().await.unwrap();
    sqlx::query("SELECT pg_advisory_lock(7461)")
        .execute(&mut *conn)
        .await
        .unwrap();
    let exists: bool =
        sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM pg_database WHERE datname = $1)")
            .bind(&template.name)
            .fetch_one(&mut *conn)
            .await
            .unwrap();
    if !exists {
        let partial = format!("t_{}", new_id().replace('-', ""));
        sqlx::query(sqlx::AssertSqlSafe(format!("CREATE DATABASE {partial}")))
            .execute(&mut *conn)
            .await
            .unwrap();
        let made = Db::connect(&template.url(&partial)).await.unwrap();
        made.migrate(&MIGRATIONS).await.unwrap();
        made.pool().close().await;
        sqlx::query(sqlx::AssertSqlSafe(format!(
            "ALTER DATABASE {partial} RENAME TO {}",
            template.name
        )))
        .execute(&mut *conn)
        .await
        .unwrap();
    }
    sqlx::query("SELECT pg_advisory_unlock(7461)")
        .execute(&mut *conn)
        .await
        .unwrap();
    template
}

async fn prepare_sqlite() -> PathBuf {
    let dir = std::env::temp_dir();
    let template = dir.join(format!("loamz-data-template-{}.db", schema_fingerprint()));
    if !template.exists() {
        // Copying a prepared database on tmpfs is cheaper than running every migration in each test.
        let partial = dir.join(format!("loamz-data-template-{}.partial", new_id()));
        let made = Db::connect(&format!("sqlite:{}?mode=rwc", partial.display()))
            .await
            .unwrap();
        made.migrate(&MIGRATIONS).await.unwrap();
        made.pool().close().await;
        std::fs::rename(&partial, &template).unwrap();
    }
    template
}

/// Every test owns its data. Only the immutable migrated template is shared.
pub async fn fresh_db(postgres: bool) -> Db {
    if postgres {
        static POSTGRES: tokio::sync::OnceCell<PostgresTemplate> =
            tokio::sync::OnceCell::const_new();
        let template = POSTGRES.get_or_init(prepare_postgres).await;
        let admin = Db::connect(&template.base).await.unwrap();
        let name = format!("t_{}", new_id().replace('-', ""));
        sqlx::query(sqlx::AssertSqlSafe(format!(
            "CREATE DATABASE {name} TEMPLATE {}",
            template.name
        )))
        .execute(admin.pool())
        .await
        .unwrap();
        Db::connect(&template.url(&name)).await.unwrap()
    } else {
        static SQLITE: tokio::sync::OnceCell<PathBuf> = tokio::sync::OnceCell::const_new();
        let template = SQLITE.get_or_init(prepare_sqlite).await;
        let file = std::env::temp_dir().join(format!("loamz-data-test-{}.db", new_id()));
        std::fs::copy(template, &file).unwrap();
        Db::connect(&format!("sqlite:{}?mode=rwc", file.display()))
            .await
            .unwrap()
    }
}

pub async fn server(db: Db) -> Server {
    server_with(db, 1024 * 1024).await
}

pub async fn server_with(db: Db, max_upload: u64) -> Server {
    server_with_limits(db, max_upload, 32).await
}

pub async fn server_with_limits(db: Db, max_upload: u64, max_active_runs: i64) -> Server {
    build(db, max_upload, max_active_runs, true).await
}

pub async fn server_with_rate_limit(db: Db, per_minute: u32, burst: u32) -> Server {
    build_with_rate_limit(
        db,
        1024 * 1024,
        32,
        true,
        None,
        None,
        None,
        None,
        TestRateLimit { per_minute, burst },
    )
    .await
}

/// A server whose directory of people is not connected.
/// A server that asks this issuer for storage credentials.
pub async fn server_with_issuer(db: Db, issuer: Arc<dyn loamz_lake::grants::Issuer>) -> Server {
    let dir = std::env::temp_dir().join(format!("loamz-data-stores-{}", new_id()));
    let own = loamz_lake::objects::Store::folder(dir);
    let places = loamz_data_server::kernel::places::Places::new(own, Some(issuer));
    build_with(db, 1024 * 1024, 32, true, Some(places), None).await
}

/// A server whose AI gateway talks to the `MLflow` at this address.
pub async fn server_with_mlflow(db: Db, url: String) -> Server {
    build_with(db, 1024 * 1024, 32, true, None, Some(url)).await
}

/// A server whose `MLflow` runs with its own access control (proposal 0013): it speaks to it signed with this key.
pub async fn server_with_native_mlflow(db: Db, url: String, key: &str) -> Server {
    build_with_rate_limit(
        db,
        1024 * 1024,
        32,
        true,
        None,
        Some(url),
        Some(key.to_owned()),
        None,
        TestRateLimit {
            per_minute: 60_000,
            burst: 1_000,
        },
    )
    .await
}

/// A server whose pipelines talk to the Airflow at this address, signed with this key.
pub async fn server_with_airflow(db: Db, url: String, key: &str) -> Server {
    build_with_rate_limit(
        db,
        1024 * 1024,
        32,
        true,
        None,
        None,
        None,
        Some((url, key.to_owned())),
        TestRateLimit {
            per_minute: 60_000,
            burst: 1_000,
        },
    )
    .await
}

/// A bucket of the local `RustFS` development service. Nothing connects to it until something is read or written.
pub fn rustfs_bucket(endpoint: &str, name: &str) -> loamz_lake::objects::Store {
    loamz_lake::objects::Store::bucket(&loamz_lake::objects::Bucket {
        endpoint: endpoint.into(),
        name: name.into(),
        key_id: "loamz-dev".into(),
        secret: "loamz-dev-only".into(),
    })
    .unwrap()
}

/// A server that keeps its own data in this bucket.
pub async fn server_on_bucket(db: Db, endpoint: &str, name: &str) -> Server {
    let own = rustfs_bucket(endpoint, name);
    let rate = TestRateLimit {
        per_minute: 60_000,
        burst: 1_000,
    };
    build_with_rate_limit(
        db,
        1024 * 1024,
        32,
        true,
        Some(loamz_data_server::kernel::places::Places::new(own, None)),
        None,
        None,
        None,
        rate,
    )
    .await
}

pub async fn server_without_directory(db: Db) -> Server {
    build(db, 1024 * 1024, 32, false).await
}

async fn build(db: Db, max_upload: u64, max_active_runs: i64, directory: bool) -> Server {
    build_with(db, max_upload, max_active_runs, directory, None, None).await
}

async fn build_with(
    db: Db,
    max_upload: u64,
    max_active_runs: i64,
    directory: bool,
    places: Option<loamz_data_server::kernel::places::Places>,
    mlflow_url: Option<String>,
) -> Server {
    build_with_rate_limit(
        db,
        max_upload,
        max_active_runs,
        directory,
        places,
        mlflow_url,
        None,
        None,
        TestRateLimit {
            per_minute: 60_000,
            burst: 1_000,
        },
    )
    .await
}

#[allow(clippy::too_many_arguments)]
async fn build_with_rate_limit(
    db: Db,
    max_upload: u64,
    max_active_runs: i64,
    directory: bool,
    places: Option<loamz_data_server::kernel::places::Places>,
    mlflow_url: Option<String>,
    mlflow_door_key: Option<String>,
    airflow: Option<(String, String)>,
    rate_limit: TestRateLimit,
) -> Server {
    let dir = std::env::temp_dir().join(format!("loamz-data-stores-{}", new_id()));
    let (airflow_url, airflow_key) = match airflow {
        Some((u, k)) => (Some(u), Some(k)),
        None => (None, None),
    };
    let settings = Settings {
        listen: "127.0.0.1:0".parse().unwrap(),
        database_url: String::new(),
        storage: Storage::Folder(dir.clone()),
        issuer: ISSUER.into(),
        storage_allow_private: true,
        storage_tls_proxy: None,
        storage_allow_http_dev: true,
        max_upload_bytes: max_upload,
        max_json_body_bytes: 1024 * 1024,
        rate_limit_per_minute: rate_limit.per_minute,
        rate_limit_burst: rate_limit.burst,
        max_active_runs,
        web_dir: None,
        mlflow_url,
        ide_upstream: None,
        ide_image: None,
        ide_idle_minutes: 0,
        git_hosts: vec!["github.com".into(), "gitlab.com".into()],
        agent_clients: vec!["loamz-agents".into()],
        directory_client: "loamz-data-directory".into(),
        directory_secret: None,
        metrics_token: None,
        mlflow_door_key: None,
        gateway_kek: None,
        superset_url: None,
        superset_data_url: None,
        smtp_url: None,
        smtp_from: Some("alerts@example.com".into()),
        superset_key: None,
        airflow_url,
        airflow_dags_dir: Some(dir.join("airflow-dags")),
        airflow_key: None,
        airflow_step_key: None,
        openbao: None,
    };
    // The database came from fresh_db, which copies the migrated template.
    let fake = Arc::new(FakeDirectory::default());
    let mail = Arc::new(FakeMailServer::start().await);
    let secrets = Secrets {
        mlflow_door_key,
        airflow_key,
        airflow_step_key: Some(STEP_KEY.into()),
        gateway_kek: Some("k".repeat(40)),
        smtp_url: Some(format!("smtp://127.0.0.1:{}", mail.port)),
        ..Secrets::default()
    };
    let mut app = App::new(&settings, &secrets, db).unwrap();
    let vault = Arc::new(FakeVault::default());
    app.vault = Some(vault.clone());
    loamz_data_server::ai::gateway::call::attach(&mut app);
    if let Some(places) = places {
        app.places = places;
    }
    loamz_data_server::storage::locations::service::attach(&app);
    app.metrics_token = Some("m".repeat(40));
    let editors = Arc::new(FakeEditorHost::default());
    app.editors = Some(editors.clone());
    if directory {
        app.directory = Some(fake.clone());
    }
    let app = shared(app);
    app.verifier.set_keys(&keys().jwks).unwrap();
    let (door, routes) = router(app.clone());
    Server {
        app,
        directory: fake,
        editors,
        vault,
        routes,
        router: door,
        dir,
        mail,
    }
}

impl Server {
    /// The folder the Airflow files of this server are written to.
    pub fn airflow_dir(&self) -> PathBuf {
        self.dir.join("airflow-dags")
    }

    pub async fn send(&self, method: &str, path: &str, token: Option<&str>, body: Body) -> Reply {
        self.send_with_header(method, path, token, body, None).await
    }

    pub async fn send_with_header(
        &self,
        method: &str,
        path: &str,
        token: Option<&str>,
        body: Body,
        extra: Option<(&str, &str)>,
    ) -> Reply {
        let extra: Vec<(&str, &str)> = extra.into_iter().collect();
        self.send_with_headers(method, path, token, body, &extra)
            .await
    }

    pub async fn send_with_headers(
        &self,
        method: &str,
        path: &str,
        token: Option<&str>,
        body: Body,
        extra: &[(&str, &str)],
    ) -> Reply {
        let mut req =
            Request::builder()
                .method(method)
                .uri(path)
                .extension(axum::extract::ConnectInfo(
                    "127.0.0.1:1234".parse::<std::net::SocketAddr>().unwrap(),
                ));
        if let Some(t) = token {
            req = req.header(header::AUTHORIZATION, format!("Bearer {t}"));
        }
        for (name, value) in extra {
            req = req.header(*name, *value);
        }
        let res = self
            .router
            .clone()
            .oneshot(req.body(body).unwrap())
            .await
            .unwrap();
        let status = res.status().as_u16();
        let content_type = res
            .headers()
            .get(header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("")
            .to_owned();
        let cache_control = res
            .headers()
            .get(header::CACHE_CONTROL)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("")
            .to_owned();
        let etag = res
            .headers()
            .get(header::ETAG)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("")
            .to_owned();
        let retry_after = res
            .headers()
            .get(header::RETRY_AFTER)
            .and_then(|v| v.to_str().ok())
            .map(str::to_owned);
        let headers = res.headers().clone();
        let bytes = res.into_body().collect().await.unwrap().to_bytes().to_vec();
        Reply {
            status,
            content_type,
            cache_control,
            etag,
            retry_after,
            headers,
            bytes,
        }
    }

    /// A request with a bearer token as given (a service principal's, say), not one minted from a [`Who`].
    pub async fn bearer(
        &self,
        method: &str,
        path: &str,
        token: &str,
        body: Option<Value>,
    ) -> Reply {
        self.send(
            method,
            path,
            Some(token),
            body.map_or_else(Body::empty, |b| Body::from(b.to_string())),
        )
        .await
    }

    pub async fn call(&self, method: &str, path: &str, who: &Who, body: Option<Value>) -> Reply {
        self.send(
            method,
            path,
            Some(&token(who)),
            body.map_or_else(Body::empty, |b| Body::from(b.to_string())),
        )
        .await
    }

    pub async fn get(&self, path: &str, who: &Who) -> Reply {
        self.call("GET", path, who, None).await
    }

    pub async fn post(&self, path: &str, who: &Who, body: Value) -> Reply {
        self.call("POST", path, who, Some(body)).await
    }

    pub async fn put(&self, path: &str, who: &Who, body: Value) -> Reply {
        self.call("PUT", path, who, Some(body)).await
    }

    pub async fn delete(&self, path: &str, who: &Who) -> Reply {
        self.call("DELETE", path, who, None).await
    }

    pub async fn upload(
        &self,
        ws: &str,
        volume: &str,
        path: &str,
        who: &Who,
        bytes: &[u8],
    ) -> Reply {
        self.send(
            "PUT",
            &format!("/api/v1/workspaces/{ws}/volumes/{volume}/files/{path}"),
            Some(&token(who)),
            Body::from(bytes.to_vec()),
        )
        .await
    }

    pub async fn download(&self, ws: &str, volume: &str, path: &str, who: &Who) -> Reply {
        self.get(
            &format!("/api/v1/workspaces/{ws}/volumes/{volume}/files/{path}"),
            who,
        )
        .await
    }

    /// Creates the Data account of `acme` (by `ana`, who holds the Keycloak role) and a workspace in it; returns the workspace id.
    pub async fn acme(&self) -> String {
        let r = self
            .post(&format!("/api/v1/orgs/{ACME}/account"), &ana(), json!({}))
            .await;
        assert_eq!(r.status, 201, "creating the account: {}", r.text());
        self.workspace(&ana(), ACME, "Main").await
    }

    pub async fn workspace(&self, who: &Who, org: &str, name: &str) -> String {
        let r = self
            .post(
                &format!("/api/v1/orgs/{org}/workspaces"),
                who,
                json!({"name": name}),
            )
            .await;
        assert_eq!(r.status, 201, "creating workspace {name}: {}", r.text());
        r.json()["id"].as_str().unwrap().to_owned()
    }

    /// Assigns people (as principals) to a workspace as users.
    pub async fn assign(&self, ws: &str, who: &[&Who]) {
        for w in who {
            let r = self
                .put(
                    &format!("/api/v1/workspaces/{ws}/members"),
                    &ana(),
                    json!({"principal": w.id(), "role": "user"}),
                )
                .await;
            assert_eq!(r.status, 204, "assigning {}: {}", w.sub, r.text());
        }
    }

    /// Creates something and returns its id, failing the test if it is refused.
    pub async fn make(&self, ws: &str, who: &Who, kind: &str, parent: &str, name: &str) -> String {
        if kind == "table" {
            return self.table(ws, who, parent, name, "").await;
        }
        let mut body = json!({"kind": kind, "parent_id": parent, "name": name});
        if kind == "function" {
            body["definition"] = json!({"language":"sql", "description":"", "parameters":[], "body":"select 1", "reads":[]});
        }
        let r = self
            .post(&format!("/api/v1/workspaces/{ws}/securables"), who, body)
            .await;
        assert_eq!(r.status, 201, "creating {kind} {name}: {}", r.text());
        r.json()["id"].as_str().unwrap().to_owned()
    }

    /// An Iceberg table with one column, made the way a screen makes one.
    pub async fn table(
        &self,
        ws: &str,
        who: &Who,
        schema: &str,
        name: &str,
        class: &str,
    ) -> String {
        let r = self
            .post(
                &format!("/api/v1/workspaces/{ws}/tables"),
                who,
                json!({"parent_id": schema, "name": name, "classification": class, "columns": [{"name": "id", "type": "long"}]}),
            )
            .await;
        assert_eq!(r.status, 201, "creating table {name}: {}", r.text());
        r.json()["id"].as_str().unwrap().to_owned()
    }

    pub async fn grant(&self, ws: &str, who: &Who, on: &str, principal: &str, role: &str) {
        let r = self
            .put(
                &format!("/api/v1/workspaces/{ws}/securables/{on}/grants"),
                who,
                json!({"principal": principal, "role": role}),
            )
            .await;
        assert_eq!(
            r.status,
            204,
            "granting {role} to {principal}: {}",
            r.text()
        );
    }

    /// Runs queued tasks until none is left due.
    pub async fn work(&self) -> usize {
        let mut n = 0;
        while loamz_data_server::governance::lifecycle::service::run_once(
            &self.app,
            loamz_data_server::kernel::now_ms(),
        )
        .await
        .unwrap()
        {
            n += 1;
        }
        n
    }

    /// The folder of a table or volume in the test store: `<workspace>/<catalog>/<id>`, or just `<id>` for an old one. A folder that
    /// is gone is a path that does not exist.
    pub fn store_dir(&self, id: &str) -> PathBuf {
        fn find(dir: &std::path::Path, id: &str, depth: usize) -> Option<PathBuf> {
            for entry in std::fs::read_dir(dir).ok()?.flatten() {
                let path = entry.path();
                if path.file_name().is_some_and(|n| n == id) {
                    return Some(path);
                }
                if depth > 0
                    && path.is_dir()
                    && let Some(found) = find(&path, id, depth - 1)
                {
                    return Some(found);
                }
            }
            None
        }
        find(&self.dir, id, 2).unwrap_or_else(|| self.dir.join(id))
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// The organization's account admin: holds the Keycloak role that lets them create the account.
pub fn ana() -> Who {
    member("ana").with_role("account-admin")
}
pub fn bob() -> Who {
    member("bob")
}
pub fn cy() -> Who {
    member("cy")
}
pub fn zed() -> Who {
    member("zed")
}

/// A mail server on this machine that keeps what it is sent. Every test server sends to its own.
pub struct FakeMailServer {
    pub port: u16,
    pub received: Arc<tokio::sync::Mutex<Vec<String>>>,
    pub shutdown: tokio::sync::broadcast::Sender<()>,
}

impl FakeMailServer {
    pub async fn start() -> Self {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let received = Arc::new(tokio::sync::Mutex::new(Vec::new()));
        let (tx, mut rx) = tokio::sync::broadcast::channel::<()>(1);
        let rec = received.clone();

        tokio::spawn(async move {
            loop {
                tokio::select! {
                    _ = rx.recv() => break,
                    accept_res = listener.accept() => {
                        let Ok((mut socket, _)) = accept_res else { break; };
                        let rec_inner = rec.clone();
                        tokio::spawn(async move {
                            use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
                            let (reader, mut writer) = socket.split();
                            let mut reader = BufReader::new(reader);
                            let mut line = String::new();

                            let _ = writer.write_all(b"220 mail.example.test ESMTP\r\n").await;
                            loop {
                                line.clear();
                                if reader.read_line(&mut line).await.unwrap_or(0) == 0 {
                                    break;
                                }
                                if line.starts_with("EHLO") || line.starts_with("HELO") {
                                    let _ = writer.write_all(b"250-mail.example.test\r\n250 HELP\r\n").await;
                                } else if line.starts_with("MAIL FROM") {
                                    let _ = writer.write_all(b"250 2.1.0 Ok\r\n").await;
                                } else if line.starts_with("RCPT TO") {
                                    let _ = writer.write_all(b"250 2.1.5 Ok\r\n").await;
                                } else if line.starts_with("DATA") {
                                    let _ = writer.write_all(b"354 End data with <CR><LF>.<CR><LF>\r\n").await;
                                    let mut email_data = String::new();
                                    loop {
                                        line.clear();
                                        if reader.read_line(&mut line).await.unwrap_or(0) == 0 {
                                            break;
                                        }
                                        if line == ".\r\n" || line == ".\n" {
                                            break;
                                        }
                                        email_data.push_str(&line);
                                    }
                                    // Undo quoted-printable (soft line breaks and "="), as a mail reader would.
                                    let plain = email_data.replace("=\r\n", "").replace("=3D", "=");
                                    rec_inner.lock().await.push(plain);
                                    let _ = writer.write_all(b"250 2.0.0 Ok: queued\r\n").await;
                                } else if line.starts_with("QUIT") {
                                    let _ = writer.write_all(b"221 2.0.0 Bye\r\n").await;
                                    break;
                                }
                            }
                        });
                    }
                }
            }
        });

        Self {
            port,
            received,
            shutdown: tx,
        }
    }
}

use std::{
    collections::{HashMap, HashSet},
    time::Duration,
};

use async_trait::async_trait;
use futures_util::StreamExt;
use serde::{Serialize, de::DeserializeOwned};
use serde_json::{Value, json};
use sqlx::Row;
use utoipa::ToSchema;

use super::{
    embedder::GatewayEmbedder,
    extractor::GatewayExtractor,
    model::{
        Definition, GraphRecord, LeftOut, MAX_CHUNKS, OutlineRecord, OutputRecord, RefreshMode,
        Source, Strategy, fnmatch, node_id, object_path, validate,
    },
    store::{self, Chunk, IndexTask, Outline},
};
use crate::{
    compute::{
        model::Run,
        model::mount_names,
        service::{self as compute, Ctx as ComputeCtx, JobRequest},
    },
    governance::{
        audit::{model::Who, service::Uow},
        catalogs::{
            model::{Draft, Kind, Securable},
            service as catalogs,
        },
        context::WsCtx,
        iam::service as iam,
        orgs::service as orgs,
        workspaces::service as workspaces,
    },
    kernel::{
        auth::{Identity, Kind as IdentityKind, OrgRef},
        authz::Privilege,
        error::{Error, Result},
        hash_secret,
        models::{Asker, EndpointKind},
        new_id, now_ms,
        state::{App, Shared},
    },
    storage::volumes::{service::Ask, workspace_files},
};

const OUTPUT_FILE_LIMIT: usize = 64 * 1024 * 1024;
const OUTPUT_TOTAL_LIMIT: usize = 256 * 1024 * 1024;
/// A graph strategy asks the model once per chunk; this is the most one run asks about.
const MAX_GRAPH_CHUNKS: usize = 5000;
/// A knowledge base that refreshes on change is looked at this often, the first time this long after it was made, and the look starts an index
/// at most `MAX_AUTOMATIC_PER_HOUR` times an hour (a source that keeps changing, or a failing index, does not run up the models' bill).
const CHECK_EVERY_MS: i64 = 15 * 60 * 1000;
const FIRST_CHECK_MS: i64 = 60 * 1000;
const MAX_AUTOMATIC_PER_HOUR: i64 = 2;
const HOUR_MS: i64 = 60 * 60 * 1000;
/// The most files an index names as left out, and how many of them a person is shown.
const MAX_LEFT_OUT: usize = 5000;
const SHOWN_LEFT_OUT: usize = 50;
/// What the job reads of one file and of all files (`index_job.py`); a source bigger than that cannot be indexed, so it cannot be checked either.
/// The most files one index run reads of all its sources (the list goes to the job in its script).
const MAX_FILES: usize = 5000;
const MAX_FILE_BYTES: u64 = 32 * 1024 * 1024;
const MAX_TOTAL_BYTES: u64 = 256 * 1024 * 1024;

#[async_trait]
pub trait TraceSink: Send + Sync {
    async fn record_search(
        &self,
        ws: &str,
        kb_id: &str,
        caller: &str,
        query: &str,
        result_count: usize,
        strategy: &str,
    ) -> Result<()>;
}

#[derive(Default)]
pub struct NoopTraceSink;

#[async_trait]
impl TraceSink for NoopTraceSink {
    async fn record_search(
        &self,
        _ws: &str,
        _kb_id: &str,
        _caller: &str,
        _query: &str,
        _result_count: usize,
        _strategy: &str,
    ) -> Result<()> {
        Ok(())
    }
}

#[derive(Clone, Debug)]
pub struct SearchRequest {
    pub query: String,
    pub strategy: String,
    pub k: usize,
    pub path_prefix: String,
}

#[derive(Clone)]
struct Document {
    source_id: String,
    path: String,
    content_hash: String,
}

struct IndexedChunk {
    chunk: Chunk,
    content_hash: String,
}

struct IndexedOutput {
    left_out: Vec<LeftOut>,
    documents: Vec<Document>,
    chunks: Vec<IndexedChunk>,
    outlines: Vec<OutlineRecord>,
    graph: Vec<GraphRecord>,
}

/// Creates the securable and its checked definition in one audited transaction.
pub async fn create(
    app: &App,
    ctx: &WsCtx,
    draft: Draft,
    definition: Definition,
) -> Result<Securable> {
    if draft.kind != Kind::KnowledgeBase {
        return Err(Error::Invalid("expected a knowledge base".into()));
    }
    validate(&definition).map_err(Error::Invalid)?;
    check_models(app, ctx, &definition).await?;
    let body = serde_json::to_string(&definition)
        .map_err(|e| Error::Internal(format!("could not save the knowledge definition: {e}")))?;
    let description = definition.description.clone();
    let refresh = definition.refresh.mode;
    let mut created = catalogs::create_with(
        app,
        &ctx.identity,
        &ctx.workspace.id,
        ctx.org(),
        &ctx.sides,
        draft,
        move |tx, entry| {
            Box::pin(async move {
                sqlx::query(
                    "UPDATE securables SET description = $2, description_folded = $3 WHERE id = $1",
                )
                .bind(&entry.id)
                .bind(&description)
                .bind(description.to_lowercase())
                .execute(&mut *tx)
                .await?;
                let now = now_ms();
                store::insert_definition(
                    &mut *tx,
                    &entry.id,
                    &body,
                    refresh,
                    now.saturating_add(FIRST_CHECK_MS),
                    now,
                )
                .await
            })
        },
    )
    .await?;
    created.description = Some(definition.description);
    Ok(created)
}

/// The endpoints a definition names must be there, of the right kind, and the person's to use.
async fn check_models(app: &App, ctx: &WsCtx, definition: &Definition) -> Result<()> {
    let who = asker(ctx);
    if let Some(name) = definition.embedding_endpoint() {
        app.models()?
            .require(app, &who, name, EndpointKind::Embedding)
            .await?;
    }
    for name in definition.extractors() {
        app.models()?
            .require(app, &who, name, EndpointKind::Chat)
            .await?;
    }
    Ok(())
}

/// Who a model is called for: the person of this request, in its workspace.
fn asker(ctx: &WsCtx) -> Asker<'_> {
    Asker {
        identity: &ctx.identity,
        workspace: &ctx.workspace.id,
    }
}

#[derive(Serialize, ToSchema)]
pub struct KnowledgeBase {
    id: String,
    name: String,
    description: String,
    strategies: Vec<&'static str>,
    refresh: RefreshStatus,
    state: &'static str,
    documents: i64,
    chunks: i64,
    #[schema(required = true)]
    indexed_ms: Option<i64>,
    #[schema(required = true)]
    last_run: Option<IndexRun>,
    #[serde(skip_serializing_if = "Option::is_none")]
    definition: Option<Definition>,
}

#[derive(Serialize, ToSchema)]
struct RefreshStatus {
    mode: &'static str,
    // Absent: not asked; null: asked, never checked; a number: when. The three are different answers.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[allow(clippy::option_option)]
    checked_ms: Option<Option<i64>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    note: Option<String>,
}

#[derive(Serialize, ToSchema)]
struct IndexRun {
    run_id: String,
    state: String,
    error: String,
    at_ms: i64,
    automatic: bool,
    left_out_count: usize,
    left_out: Vec<UnindexedView>,
}

/// A file the index left out, as the person is told of it: which, and why.
#[derive(Serialize, ToSchema)]
struct UnindexedView {
    path: String,
    reason: String,
}

#[derive(Serialize, ToSchema)]
pub struct SearchResult {
    items: Vec<KnowledgeMatch>,
    trace_id: String,
}

#[derive(Serialize, ToSchema)]
#[serde(untagged)]
enum KnowledgeMatch {
    Passage(Passage),
    Section(Section),
}

#[derive(Serialize, ToSchema)]
struct Passage {
    text: String,
    source: String,
    path: String,
    section: String,
    score: f32,
    strategy: String,
}

#[derive(Serialize, ToSchema)]
pub struct Section {
    source: String,
    path: String,
    node_id: String,
    parent_id: String,
    title: String,
    level: i64,
    text: String,
    score: f32,
    strategy: String,
}

/// The knowledge base as the caller may see it: its state and numbers, and (to those who may change it) the sources it reads.
///
/// # Errors
/// Not allowed (or not there: the same answer).
pub async fn get(app: &App, ctx: &WsCtx, id: &str) -> Result<KnowledgeBase> {
    let (entry, target) = catalogs::target_in(app, &ctx.workspace.id, ctx.org(), id).await?;
    if entry.kind != Kind::KnowledgeBase {
        return Err(Error::NotFound("not found".into()));
    }
    iam::require(
        app,
        &ctx.identity,
        ctx.org(),
        &ctx.sides,
        Privilege::Select,
        &target,
    )
    .await?;
    let body = store::definition(app.db.pool(), id)
        .await?
        .ok_or_else(|| Error::NotFound("not found".into()))?;
    let definition: Definition = serde_json::from_str(&body)
        .map_err(|e| Error::Internal(format!("bad stored knowledge definition: {e}")))?;
    let may_change = iam::may(
        app,
        &ctx.identity,
        ctx.org(),
        &ctx.sides,
        Privilege::Modify,
        &target,
    )
    .await?;
    let status = store::status(app.db.pool(), id).await?;
    let state = match &status.last_run {
        None => "not_indexed",
        Some(run) if run.state == "queued" || run.state == "processing" => "indexing",
        Some(run) if run.state == "failed" && status.chunks == 0 => "failed",
        Some(_) if status.chunks == 0 && status.documents == 0 => "not_indexed",
        Some(_) => "ready",
    };
    let last_run = status.last_run.map(|run| IndexRun {
        run_id: run.run_id,
        state: run.state,
        error: run.error,
        at_ms: run.at_ms,
        automatic: run.auto,
        left_out_count: run.left_out.len(),
        left_out: run
            .left_out
            .into_iter()
            .take(SHOWN_LEFT_OUT)
            .map(|f| UnindexedView {
                path: f.path,
                reason: f.reason,
            })
            .collect(),
    });
    let mut refresh = RefreshStatus {
        mode: definition.refresh.mode.as_str(),
        checked_ms: None,
        note: None,
    };
    if may_change && definition.refresh.mode == RefreshMode::OnChange {
        let (checked_ms, note) = store::check_state(app.db.pool(), id).await?;
        refresh.checked_ms = Some((checked_ms > 0).then_some(checked_ms));
        refresh.note = Some(note);
    }
    Ok(KnowledgeBase {
        id: entry.id,
        name: entry.name,
        description: definition.description.clone(),
        strategies: definition
            .strategies
            .iter()
            .map(|s| match s {
                Strategy::Hybrid { .. } => "hybrid",
                Strategy::Tree => "tree",
                Strategy::Graph { .. } => "graph",
            })
            .collect(),
        refresh,
        state,
        documents: status.documents,
        chunks: status.chunks,
        indexed_ms: status.indexed_ms,
        last_run,
        definition: may_change.then_some(definition),
    })
}

/// A knowledge base the person may index, with its sources found and each of them checked against the person's current rights.
struct Plan {
    entry: Securable,
    definition: Definition,
    /// `(source, the volume or table it names, the folder in the volume)`
    sources: Vec<(Source, Securable, String)>,
}

/// Everything an index needs to be allowed: MODIFY on the knowledge base, the endpoints its definition names, and the right to read each source,
/// as of now. A person who may not see a thing is told it is not there.
async fn plan(app: &App, ctx: &WsCtx, id: &str) -> Result<Plan> {
    let (entry, target) = catalogs::target_in(app, &ctx.workspace.id, ctx.org(), id).await?;
    if entry.kind != Kind::KnowledgeBase {
        return Err(Error::NotFound("not found".into()));
    }
    iam::require(
        app,
        &ctx.identity,
        ctx.org(),
        &ctx.sides,
        Privilege::Modify,
        &target,
    )
    .await?;
    if ctx.identity.kind != IdentityKind::Person {
        return Err(Error::NotFound("not found".into()));
    }
    let definition = get_definition(app, id).await?;
    check_models(app, ctx, &definition).await?;

    let mut resolved = Vec::new();
    for source in &definition.sources {
        let (catalog, schema, name, folder) = object_path(source.path())
            .ok_or_else(|| Error::Internal("bad stored knowledge source".into()))?;
        let path = vec![catalog.to_owned(), schema.to_owned(), name.to_owned()];
        let (object, source_target) =
            catalogs::resolve(app, &ctx.workspace.id, ctx.org(), &path).await?;
        let expected = match source {
            Source::Volume { .. } => Kind::Volume,
            Source::Table { .. } => Kind::Table,
        };
        if object.kind != expected || object.classification == "sealed" {
            return Err(Error::NotFound("not found".into()));
        }
        let need = if expected == Kind::Volume {
            Privilege::ReadVolume
        } else {
            Privilege::Select
        };
        iam::require(
            app,
            &ctx.identity,
            ctx.org(),
            &ctx.sides,
            need,
            &source_target,
        )
        .await
        .map_err(|error| match error {
            Error::Denied(_) | Error::NotFound(_) => Error::NotFound("not found".into()),
            other => other,
        })?;
        if expected == Kind::Table
            && catalogs::is_restricted(app, &ctx.identity, ctx.org(), &ctx.sides, &object.id)
                .await?
        {
            return Err(Error::Invalid(
                "a table with row or column rules cannot be indexed by a job".into(),
            ));
        }
        resolved.push((source.clone(), object, folder.to_owned()));
    }
    Ok(Plan {
        entry,
        definition,
        sources: resolved,
    })
}

/// Queues a server-authored indexing script as the person who asked. `rebuild` indexes every document again from scratch, which is how an index
/// goes on after the embedding endpoint's model changed.
pub async fn index(app: &App, ctx: &WsCtx, id: &str, rebuild: bool) -> Result<Run> {
    let planned = plan(app, ctx, id).await?;
    queue_index(app, ctx, planned, rebuild, false).await
}

/// Queues the job of a planned index. `auto`: the check for changed files asked for it, as the knowledge base's owner.
async fn queue_index(
    app: &App,
    ctx: &WsCtx,
    planned: Plan,
    rebuild: bool,
    auto: bool,
) -> Result<Run> {
    let Plan {
        entry,
        definition,
        sources: resolved,
    } = planned;
    let id = entry.id.as_str();
    let mut input_ids = Vec::new();
    let mut read_ids = Vec::new();
    let mut input_names = Vec::new();
    let mut read_names = Vec::new();
    let mut marks = serde_json::Map::new();
    for (_, object, _) in &resolved {
        if object.kind == Kind::Table {
            input_ids.push(object.id.clone());
            input_names.push(object.name.clone());
            marks.insert(object.id.clone(), json!(object.metadata));
        } else {
            read_ids.push(object.id.clone());
            read_names.push(object.name.clone());
        }
    }

    let mut names = input_names;
    names.extend(read_names);
    let mounts = mount_names(&names);
    let mut table_at = 0;
    let mut volume_at = input_ids.len();
    let mut job_sources = Vec::with_capacity(resolved.len());
    for (source, object, folder) in resolved {
        let mount = if object.kind == Kind::Table {
            let mount = mounts[table_at].clone();
            table_at += 1;
            mount
        } else {
            let mount = mounts[volume_at].clone();
            volume_at += 1;
            mount
        };
        let mut item = json!({
            "id": object.id,
            "kind": object.kind.as_str(),
            "mount": mount,
            "folder": folder,
            "path": source.path(),
            "object": source.path().split('/').next().unwrap_or_default()
        });
        if let Source::Volume { ref globs, .. } = source {
            item["globs"] = json!(globs);
            // The sandbox may read files but not list a folder: the server lists it and chooses the files, as the refresh check does.
            let files = volume_listing(app, &object.folder, &folder, globs).await?;
            if files.len() > MAX_FILES {
                return Err(Error::Invalid(format!(
                    "{} has more than {MAX_FILES} files that its patterns choose: index a narrower folder or choose fewer files",
                    source.path()
                )));
            }
            item["files"] = json!(files);
        }
        if let Source::Table {
            ref text_column,
            ref id_column,
            ..
        } = source
        {
            item["text_column"] = json!(text_column);
            item["id_column"] = json!(id_column);
        }
        job_sources.push(item);
    }
    let output = workspace_files::ensure(
        app,
        &Ask {
            identity: &ctx.identity,
            workspace: &ctx.workspace.id,
            org: ctx.org(),
            sides: &ctx.sides,
        },
    )
    .await?
    .home
    .id;
    let job_spec = json!({
        "workspace": ctx.workspace.id,
        "sources": job_sources,
        "strategies": definition.strategies
    });
    let script = index_script(&job_spec)?;
    let job = JobRequest {
        title: format!("Index {}", entry.name),
        script,
        file: None,
        inputs: input_ids,
        reads: read_ids,
        python_path: Vec::new(),
        secrets: Vec::new(),
        connections: Vec::new(),
        commit: None,
        output,
        table_writes: Vec::new(),
        fetch: None,
        features: None,
        target: None,
        memory_mb: Some(512),
        cpu_millis: None,
        timeout_s: Some(600),
    };
    let compute_ctx = ComputeCtx {
        identity: &ctx.identity,
        workspace: &ctx.workspace,
        standing: ctx.standing,
        sides: &ctx.sides,

        pipeline_run: None,
        function_call: None,
    };
    compute::submit_knowledge_job(
        app,
        &compute_ctx,
        job,
        compute::KnowledgeIndex {
            kb_id: id.to_owned(),
            embedding: definition
                .embedding_endpoint()
                .unwrap_or_default()
                .to_owned(),
            rebuild,
            auto,
            marks: serde_json::Value::Object(marks).to_string(),
        },
    )
    .await
}

fn index_script(spec: &Value) -> Result<String> {
    use base64::{Engine, engine::general_purpose::STANDARD};
    let bytes = serde_json::to_vec(spec)
        .map_err(|e| Error::Internal(format!("could not encode indexing inputs: {e}")))?;
    Ok(include_str!("index_job.py").replace("__SPEC__", &STANDARD.encode(bytes)))
}

/// Searches the indexed data and drops every result the caller cannot currently read.
pub async fn search(app: &App, ctx: &WsCtx, id: &str, req: SearchRequest) -> Result<SearchResult> {
    if req.query.trim().is_empty()
        || req.query.chars().count() > 4000
        || !(1..=100).contains(&req.k)
    {
        return Err(Error::Invalid(
            "query must be 1 to 4000 characters and k must be 1 to 100".into(),
        ));
    }
    let (_entry, _target) = knowledge_base(app, ctx, id, Privilege::Select).await?;
    let definition = get_definition(app, id).await?;
    let strategy = choose_strategy(&definition, &req.strategy)?;
    let terms = tokens(&req.query);
    if terms.is_empty() {
        return Err(Error::Invalid(
            "query must contain a searchable word".into(),
        ));
    }

    let items = if strategy == "tree" {
        search_tree(app, ctx, id, &req, &terms).await?
    } else {
        search_chunks(app, ctx, id, &req, &terms, strategy, &definition).await?
    };
    finish_search(
        &NoopTraceSink,
        &ctx.workspace.id,
        id,
        &ctx.identity.subject,
        &req.query,
        strategy,
        items,
    )
    .await
}

async fn finish_search(
    sink: &dyn TraceSink,
    ws: &str,
    kb_id: &str,
    caller: &str,
    query: &str,
    strategy: &str,
    items: Vec<KnowledgeMatch>,
) -> Result<SearchResult> {
    sink.record_search(ws, kb_id, caller, query, items.len(), strategy)
        .await?;
    Ok(SearchResult {
        items,
        trace_id: new_id(),
    })
}

fn choose_strategy(definition: &Definition, requested: &str) -> Result<&'static str> {
    let has = |name| match name {
        "hybrid" => definition
            .strategies
            .iter()
            .any(|s| matches!(s, Strategy::Hybrid { .. })),
        "tree" => definition
            .strategies
            .iter()
            .any(|s| matches!(s, Strategy::Tree)),
        "graph" => definition
            .strategies
            .iter()
            .any(|s| matches!(s, Strategy::Graph { .. })),
        _ => false,
    };
    match requested {
        "auto" => ["hybrid", "tree", "graph"]
            .into_iter()
            .find(|name| has(name))
            .ok_or_else(|| Error::Invalid("no search strategy is configured".into())),
        name if has(name) => Ok(match name {
            "hybrid" => "hybrid",
            "tree" => "tree",
            _ => "graph",
        }),
        "hybrid" | "tree" | "graph" => Err(Error::Invalid(
            "that search strategy is not configured".into(),
        )),
        _ => Err(Error::Invalid(
            "strategy must be hybrid, tree, graph or auto".into(),
        )),
    }
}

async fn search_chunks(
    app: &App,
    ctx: &WsCtx,
    kb_id: &str,
    req: &SearchRequest,
    terms: &[String],
    strategy: &str,
    definition: &Definition,
) -> Result<Vec<KnowledgeMatch>> {
    let mut source_cache = HashMap::new();
    let source_ids = visible_source_ids(app, ctx, kb_id, &mut source_cache).await?;
    let all = store::chunks(app.db.pool(), kb_id, &source_ids).await?;
    let wanted = if strategy == "graph" {
        let mut conn = app.db.pool().acquire().await?;
        store::graph_matches(&mut conn, kb_id, terms, &source_ids).await?
    } else {
        Vec::new()
    };
    let mut allowed = Vec::new();
    for chunk in all {
        if !path_matches(&chunk.path, &req.path_prefix) {
            continue;
        }
        if strategy == "graph" && !wanted.contains(&chunk.chunk_id) {
            continue;
        }
        if source_readable(
            app,
            ctx,
            &chunk.source_id,
            &chunk.source_kind,
            &mut source_cache,
        )
        .await?
        {
            allowed.push(chunk);
        }
    }

    // Nothing to compare with: the gateway is not asked.
    let query_vector = if strategy == "hybrid" && !allowed.is_empty() {
        let endpoint = definition.embedding_endpoint().ok_or_else(|| {
            Error::Internal("a hybrid knowledge base names no embedding endpoint".into())
        })?;
        let (size, model) = store::vector_info(app.db.pool(), kb_id).await?;
        let mut embedded = GatewayEmbedder::new(
            app,
            asker(ctx),
            endpoint,
            "searching this knowledge base needs access to its embedding endpoint: ask a workspace admin".into(),
        )
        .embed(std::slice::from_ref(&req.query))
        .await?;
        let vector = embedded.vectors.remove(0);
        if vector.len() != size || embedded.model != model {
            return Err(stale_index(size, vector.len(), &model, &embedded.model));
        }
        Some((vector, size))
    } else {
        None
    };
    let mut ranked = Vec::new();
    for chunk in allowed {
        let keyword = term_score(terms, &chunk.tokens);
        let score = if let Some((query, size)) = &query_vector {
            let vector = store::decode_vector(&chunk.embedding, *size)
                .ok_or_else(|| Error::Internal("a stored knowledge vector is invalid".into()))?;
            keyword * 0.5 + ((cosine(query, &vector) + 1.0) * 0.5) * 0.5
        } else {
            keyword
        };
        if score > 0.0 {
            ranked.push((score, chunk));
        }
    }
    ranked.sort_by(|(a, x), (b, y)| {
        b.total_cmp(a)
            .then_with(|| x.path.cmp(&y.path))
            .then_with(|| x.chunk_id.cmp(&y.chunk_id))
    });
    Ok(ranked
        .into_iter()
        .take(req.k)
        .map(|(score, chunk)| {
            KnowledgeMatch::Passage(Passage {
                text: chunk.text,
                source: chunk.source_id,
                path: chunk.path,
                section: chunk.section,
                score,
                strategy: strategy.to_owned(),
            })
        })
        .collect())
}

/// The endpoint no longer makes the vectors the index holds (another model, or vectors of another size).
fn stale_index(had: usize, now: usize, was: &str, is: &str) -> Error {
    Error::Conflict(format!(
        "the embedding endpoint's model changed since this knowledge base was indexed (it made vectors of {had} numbers with `{was}`, \
         it now makes {now} with `{is}`): index it again with rebuild"
    ))
}

async fn search_tree(
    app: &App,
    ctx: &WsCtx,
    kb_id: &str,
    req: &SearchRequest,
    terms: &[String],
) -> Result<Vec<KnowledgeMatch>> {
    let mut source_cache = HashMap::new();
    let source_ids = visible_source_ids(app, ctx, kb_id, &mut source_cache).await?;
    let nodes = store::outline(app.db.pool(), kb_id, "", &source_ids).await?;
    let mut visible = Vec::new();
    for node in nodes {
        if !path_matches(&node.path, &req.path_prefix) {
            continue;
        }
        if source_readable(app, ctx, &node.source_id, "any", &mut source_cache).await? {
            visible.push(node);
        }
    }
    let mut ranked = visible
        .into_iter()
        .map(|node| {
            let score = term_score(terms, &tokens(&format!("{} {}", node.title, node.text)));
            (score, node)
        })
        .filter(|(score, _)| *score > 0.0)
        .collect::<Vec<_>>();
    ranked.sort_by(|(a, x), (b, y)| {
        b.total_cmp(a)
            .then_with(|| x.path.cmp(&y.path))
            .then_with(|| x.node_id.cmp(&y.node_id))
    });
    Ok(ranked
        .into_iter()
        .take(req.k)
        .map(|(score, node)| KnowledgeMatch::Section(outline_view(node, score, "tree")))
        .collect())
}

/// The outline visible through the caller's current source grants.
pub async fn outline(app: &App, ctx: &WsCtx, id: &str, path: &str) -> Result<Vec<Section>> {
    knowledge_base(app, ctx, id, Privilege::Select).await?;
    if path.len() > 512 || path.contains("..") || path.contains('\\') {
        return Err(Error::Invalid("path must be a plain relative path".into()));
    }
    let mut cache = HashMap::new();
    let source_ids = visible_source_ids(app, ctx, id, &mut cache).await?;
    let nodes = store::outline(app.db.pool(), id, path, &source_ids).await?;
    let mut visible = Vec::new();
    for node in nodes {
        if source_readable(app, ctx, &node.source_id, "any", &mut cache).await? {
            visible.push(outline_view(node, 0.0, "tree"));
        }
    }
    Ok(visible)
}

/// Reads one section only if the caller still has access to its source.
pub async fn section(
    app: &App,
    ctx: &WsCtx,
    id: &str,
    path: &str,
    node_id: &str,
) -> Result<Section> {
    knowledge_base(app, ctx, id, Privilege::Select).await?;
    let node = store::section(app.db.pool(), id, path, node_id)
        .await?
        .ok_or_else(|| Error::NotFound("not found".into()))?;
    if !source_readable(app, ctx, &node.source_id, "any", &mut HashMap::new()).await? {
        return Err(Error::NotFound("not found".into()));
    }
    Ok(outline_view(node, 0.0, "tree"))
}

async fn knowledge_base(
    app: &App,
    ctx: &WsCtx,
    id: &str,
    need: Privilege,
) -> Result<(Securable, crate::kernel::authz::Target)> {
    let (entry, target) = catalogs::target_in(app, &ctx.workspace.id, ctx.org(), id).await?;
    if entry.kind != Kind::KnowledgeBase {
        return Err(Error::NotFound("not found".into()));
    }
    iam::require(app, &ctx.identity, ctx.org(), &ctx.sides, need, &target).await?;
    Ok((entry, target))
}

async fn get_definition(app: &App, id: &str) -> Result<Definition> {
    let body = store::definition(app.db.pool(), id)
        .await?
        .ok_or_else(|| Error::NotFound("not found".into()))?;
    serde_json::from_str(&body)
        .map_err(|e| Error::Internal(format!("bad stored knowledge definition: {e}")))
}

async fn source_readable(
    app: &App,
    ctx: &WsCtx,
    id: &str,
    kind: &str,
    cache: &mut HashMap<String, bool>,
) -> Result<bool> {
    if let Some(allowed) = cache.get(id) {
        return Ok(*allowed);
    }
    let (source, target) = match catalogs::target_in(app, &ctx.workspace.id, ctx.org(), id).await {
        Ok(found) => found,
        Err(Error::NotFound(_)) => return Ok(false),
        Err(error) => return Err(error),
    };
    let (expected, need) = match (kind, source.kind) {
        ("volume" | "any", Kind::Volume) => (Kind::Volume, Privilege::ReadVolume),
        ("table" | "any", Kind::Table) => (Kind::Table, Privilege::Select),
        _ => return Ok(false),
    };
    let allowed = source.kind == expected
        && iam::may(app, &ctx.identity, ctx.org(), &ctx.sides, need, &target).await?;
    cache.insert(id.to_owned(), allowed);
    Ok(allowed)
}

async fn visible_source_ids(
    app: &App,
    ctx: &WsCtx,
    kb_id: &str,
    cache: &mut HashMap<String, bool>,
) -> Result<Vec<String>> {
    let sources = store::sources(app.db.pool(), kb_id).await?;
    let mut visible = Vec::new();
    for source_id in sources {
        if source_readable(app, ctx, &source_id, "any", cache).await? {
            visible.push(source_id);
        }
    }
    Ok(visible)
}

fn outline_view(node: Outline, score: f32, strategy: &str) -> Section {
    Section {
        source: node.source_id,
        path: node.path,
        node_id: node.node_id,
        parent_id: node.parent_id,
        title: node.title,
        level: node.level,
        text: node.text,
        score,
        strategy: strategy.to_owned(),
    }
}

fn tokens(value: &str) -> Vec<String> {
    let mut seen = HashSet::new();
    value
        .split(|c: char| !c.is_alphanumeric())
        .filter(|token| !token.is_empty())
        .map(str::to_lowercase)
        .filter(|token| seen.insert(token.clone()))
        .collect()
}

fn term_score(query: &[String], document: &[String]) -> f32 {
    if query.is_empty() {
        return 0.0;
    }
    let present = query
        .iter()
        .filter(|term| document.iter().any(|word| word == *term))
        .count();
    present as f32 / query.len() as f32
}

fn path_matches(path: &str, prefix: &str) -> bool {
    prefix.is_empty() || path == prefix || path.starts_with(&format!("{prefix}/"))
}

fn cosine(left: &[f32], right: &[f32]) -> f32 {
    if left.len() != right.len() || left.is_empty() {
        return 0.0;
    }
    let (dot, l2, r2) = left
        .iter()
        .zip(right)
        .fold((0.0, 0.0, 0.0), |(dot, l2, r2), (l, r)| {
            (dot + l * r, l2 + l * l, r2 + r * r)
        });
    if l2 == 0.0 || r2 == 0.0 {
        0.0
    } else {
        dot / (l2.sqrt() * r2.sqrt())
    }
}

/// Processes at most one completed indexing job. Safe to run on multiple server instances.
pub async fn work_once(app: &App, now: i64) -> Result<bool> {
    let Some(task) = store::claim(app, now).await? else {
        return Ok(false);
    };
    if let Err(error) = process_task(app, &task).await {
        finish_failed(app, &task, &error.to_string()).await?;
    }
    Ok(true)
}

pub async fn work_forever(app: Shared) {
    let mut interval = tokio::time::interval(Duration::from_secs(2));
    loop {
        tokio::select! {
            () = app.finished.notified() => {},
            _ = interval.tick() => {},
        }
        loop {
            match work_once(&app, now_ms()).await {
                Ok(true) => {}
                Ok(false) => break,
                Err(error) => {
                    tracing::error!(error = %error, "knowledge indexing worker failed");
                    break;
                }
            }
        }
    }
}

// ---- refresh on change ------------------------------------------------------------------------------------------

/// Looks, once a minute, at the knowledge bases that refresh on change.
pub async fn refresh_forever(app: Shared) {
    let mut interval = tokio::time::interval(Duration::from_mins(1));
    loop {
        interval.tick().await;
        if let Err(error) = refresh_due(&app, now_ms()).await {
            tracing::error!(error = %error, "the knowledge refresh check failed");
        }
    }
}

/// What a look at one knowledge base came to.
#[derive(Debug, PartialEq, Eq)]
pub enum Looked {
    /// The files changed: an index was queued.
    Started,
    /// The sources are as they were indexed.
    Unchanged,
    /// Something kept the look from its work, said in plain words to the people who may change the knowledge base.
    Held(String),
}

/// Looks at every knowledge base whose look is due, and queues an index for those whose sources changed. Safe to run on several servers: each look
/// is taken by one of them. Returns how many indexes were queued.
///
/// # Errors
/// The database could not be read.
pub async fn refresh_due(app: &App, now: i64) -> Result<usize> {
    let mut started = 0;
    for due in store::due_checks(app.db.pool(), now, 50).await? {
        if !store::claim_check(
            app.db.pool(),
            &due.kb_id,
            now,
            now.saturating_add(CHECK_EVERY_MS),
        )
        .await?
        {
            continue;
        }
        let note = match look(app, &due, now).await {
            Ok(Looked::Started) => {
                started += 1;
                String::new()
            }
            Ok(Looked::Unchanged) => String::new(),
            Ok(Looked::Held(why)) => why,
            Err(Error::NotFound(_) | Error::Denied(_)) => {
                "its owner may no longer index it: they cannot see it, or a source, or a model it uses".into()
            }
            Err(error) => {
                tracing::warn!(kb = %due.kb_id, error = %error, "a knowledge base could not be looked at");
                format!("could not check for changes: {error}")
            }
        };
        store::record_check(
            app.db.pool(),
            &due.kb_id,
            now,
            &note.chars().take(300).collect::<String>(),
        )
        .await?;
    }
    Ok(started)
}

/// One look: the owner's current rights decide whether anything is read at all; the files are then compared with what the index keeps.
async fn look(app: &App, due: &store::Due, now: i64) -> Result<Looked> {
    if store::active_runs(app.db.pool(), &due.kb_id).await? > 0 {
        return Ok(Looked::Held("an index is already running".into()));
    }
    if store::automatic_since(app.db.pool(), &due.kb_id, now - HOUR_MS).await?
        >= MAX_AUTOMATIC_PER_HOUR
    {
        return Ok(Looked::Held(format!(
            "it has already been indexed {MAX_AUTOMATIC_PER_HOUR} times in the last hour because files changed; the next change is picked up later"
        )));
    }
    let Some(subject) = due.owner.strip_prefix("user:") else {
        return Ok(Looked::Held(
            "its owner is not a person, so it cannot refresh by itself: give it to a person".into(),
        ));
    };
    let owner = requester(app, subject, &due.workspace_id, &due.org_id).await?;
    let planned = plan(app, &owner, &due.kb_id).await?;
    if !sources_changed(app, &planned).await? {
        return Ok(Looked::Unchanged);
    }
    queue_index(app, &owner, planned, false, true).await?;
    Ok(Looked::Started)
}

/// Is any source different from what the last finished index read? A volume's files are compared by the hash of their bytes with what the index
/// keeps (the files it took and the ones it left out); a table by the version it had then.
async fn sources_changed(app: &App, planned: &Plan) -> Result<bool> {
    let kb_id = planned.entry.id.as_str();
    let mut conn = app.db.pool().acquire().await?;
    let known = store::known_files(&mut conn, kb_id).await?;
    let marks = store::last_marks(&mut conn, kb_id).await?;
    drop(conn);
    let mut budget = MAX_TOTAL_BYTES;
    for (source, object, folder) in &planned.sources {
        match source {
            Source::Table { .. } => {
                if marks.get(&object.id) != Some(&object.metadata) {
                    return Ok(true);
                }
            }
            Source::Volume { globs, .. } => {
                let current = volume_files(app, &object.folder, folder, globs, &mut budget).await?;
                let before: HashMap<&String, &String> = known
                    .iter()
                    .filter(|((id, _), _)| id == &object.id)
                    .map(|((_, path), hash)| (path, hash))
                    .collect();
                if current.len() != before.len()
                    || current
                        .iter()
                        .any(|(path, hash)| before.get(path) != Some(&hash))
                {
                    return Ok(true);
                }
            }
        }
    }
    Ok(false)
}

/// The files of a volume's folder that the globs choose, `(path relative to the folder, size)`, in order: what an index run reads. A `*` matches
/// `/` too (`model::fnmatch`).
async fn volume_listing(
    app: &App,
    volume_folder: &str,
    folder: &str,
    globs: &[String],
) -> Result<Vec<(String, u64)>> {
    let mut entries = app
        .places
        .list(volume_folder)
        .await
        .map_err(|_| Error::Unavailable("the source's files could not be listed".into()))?;
    entries.sort_by(|a, b| a.path.cmp(&b.path));
    let prefix = if folder.is_empty() {
        String::new()
    } else {
        format!("{folder}/")
    };
    Ok(entries
        .into_iter()
        .filter_map(|entry| {
            let relative = entry.path.strip_prefix(&prefix)?;
            globs
                .iter()
                .any(|glob| fnmatch(relative, glob))
                .then(|| (relative.to_owned(), entry.size))
        })
        .collect())
}

/// The chosen files of a volume's folder with the hash of each one's bytes, by path in the volume (a file too large to be read has the hash the
/// job gives it: of its size).
async fn volume_files(
    app: &App,
    volume_folder: &str,
    folder: &str,
    globs: &[String],
    budget: &mut u64,
) -> Result<HashMap<String, String>> {
    use sha2::{Digest, Sha256};
    let unavailable = || Error::Unavailable("the source's files could not be read".into());
    let mut found = HashMap::new();
    for (relative, size) in volume_listing(app, volume_folder, folder, globs).await? {
        let path = if folder.is_empty() {
            relative
        } else {
            format!("{folder}/{relative}")
        };
        let hash = if size > MAX_FILE_BYTES {
            hash_secret(&format!("size:{size}"))
        } else {
            *budget = budget.checked_sub(size).ok_or_else(|| {
                Error::Invalid("the sources are larger than an index job reads".into())
            })?;
            let (mut file, _) = app
                .places
                .open(volume_folder, &path)
                .await
                .map_err(|_| unavailable())?;
            let mut sha = Sha256::new();
            while let Some(part) = file.next().await {
                sha.update(part.map_err(|_| unavailable())?);
            }
            sha.finalize().iter().fold(String::new(), |mut out, b| {
                use std::fmt::Write;
                let _ = write!(out, "{b:02x}");
                out
            })
        };
        found.insert(path, hash);
    }
    Ok(found)
}

/// The person who asked for the index (or who owns the knowledge base, when the check asked), as the gateway sees them: what they may use now, not what they could when they asked.
async fn requester(app: &App, subject: &str, workspace: &str, org: &str) -> Result<WsCtx> {
    let gone = || {
        Error::Unavailable(
            "the person who asked for this index can no longer be asked on behalf of".into(),
        )
    };
    if orgs::is_erasing(app, org, &format!("user:{subject}")).await? {
        return Err(gone());
    }
    let groups = match &app.directory {
        Some(directory) => directory.groups(subject).await?,
        None => Vec::new(),
    };
    let identity = Identity {
        subject: subject.to_owned(),
        kind: IdentityKind::Person,
        client: "knowledge-worker".into(),
        name: subject.to_owned(),
        email: String::new(),
        groups,
        orgs: if org.starts_with("personal:") {
            vec![]
        } else {
            vec![OrgRef {
                id: org.to_owned(),
                alias: org.to_owned(),
            }]
        },
        roles: vec![],
        actor: None,
        scope: None,
        confined_to: None,
        only_catalogs: None,
    };
    let (workspace, standing) = workspaces::open(app, &identity, workspace)
        .await
        .map_err(|_| gone())?;
    orgs::require_active(app, &workspace.org_id).await?;
    let sides = orgs::sides(app, &identity, &workspace.org_id).await?;
    Ok(WsCtx {
        identity,
        workspace,
        standing,
        sides,
        params: HashMap::new(),
    })
}

async fn process_task(app: &App, task: &IndexTask) -> Result<()> {
    let (folder, workspace) = store::output_folder(app.db.pool(), &task.output_volume_id)
        .await?
        .ok_or_else(|| Error::Unavailable("the indexing output volume is unavailable".into()))?;
    let (kb_workspace, kb_org): (String, String) = sqlx::query_as(
        "SELECT workspace_id, org_id FROM securables WHERE id = $1 AND kind = 'knowledge_base'",
    )
    .bind(&task.kb_id)
    .fetch_optional(app.db.pool())
    .await?
    .ok_or_else(|| Error::NotFound("not found".into()))?;
    if workspace != kb_workspace {
        return Err(Error::NotFound("not found".into()));
    }
    let definition = get_definition(app, &task.kb_id).await?;
    let spec: String = sqlx::query_scalar("SELECT spec FROM runs WHERE id = $1")
        .bind(&task.run_id)
        .fetch_one(app.db.pool())
        .await?;
    let run_spec: Value = serde_json::from_str(&spec)
        .map_err(|_| Error::Internal("bad indexing run specification".into()))?;
    let source_ids = run_source_ids(&run_spec);
    let chunks = read_output(app, &folder, &task.run_id, "chunks.jsonl").await?;
    let outline = read_output(app, &folder, &task.run_id, "outline.jsonl").await?;
    if chunks.len() + outline.len() > OUTPUT_TOTAL_LIMIT {
        return Err(Error::Invalid("the indexing output is too large".into()));
    }
    let mut output = parse_output(&chunks, &outline, &source_ids)?;
    let mut conn = app.db.pool().acquire().await?;
    let existing = if task.rebuild {
        Vec::new()
    } else {
        store::state_hashes(&mut conn, &task.kb_id).await?
    };
    drop(conn);
    let existing: HashMap<(String, String), String> = existing
        .into_iter()
        .map(|(source, path, hash)| ((source, path), hash))
        .collect();
    let seen: HashSet<(String, String)> = output
        .documents
        .iter()
        .map(|doc| (doc.source_id.clone(), doc.path.clone()))
        .collect();
    let changed: HashSet<(String, String)> = output
        .documents
        .iter()
        .filter(|doc| {
            existing.get(&(doc.source_id.clone(), doc.path.clone())) != Some(&doc.content_hash)
        })
        .map(|doc| (doc.source_id.clone(), doc.path.clone()))
        .collect();
    output
        .chunks
        .retain(|row| changed.contains(&(row.chunk.source_id.clone(), row.chunk.path.clone())));
    output
        .outlines
        .retain(|row| changed.contains(&(row.source_id.clone(), row.path.clone())));

    // The model's work, as the person who asked, before anything is kept.
    let person = requester(app, &task.requested_by, &workspace, &kb_org).await?;
    let (old_size, old_model) = store::vector_info(app.db.pool(), &task.kb_id).await?;
    let mut vectors = (old_size, old_model.clone());
    if let Some(endpoint) = definition.embedding_endpoint()
        && !output.chunks.is_empty()
    {
        let texts: Vec<String> = output
            .chunks
            .iter()
            .map(|row| row.chunk.text.clone())
            .collect();
        let embedded = GatewayEmbedder::new(
            app,
            asker(&person),
            endpoint,
            format!(
                "the embedding endpoint {endpoint} is not available to the person who asked for this index: it was removed, or their access to it was taken away"
            ),
        )
        .embed(&texts)
        .await?;
        let size = embedded.vectors.first().map_or(0, Vec::len);
        let kept = !task.rebuild && old_size != 0;
        if kept && (size != old_size || embedded.model != old_model) {
            return Err(stale_index(old_size, size, &old_model, &embedded.model));
        }
        for (row, vector) in output.chunks.iter_mut().zip(&embedded.vectors) {
            row.chunk.embedding = store::vector_bytes(vector);
        }
        vectors = (size, embedded.model);
    }
    if let Some(endpoint) = definition.extractors().next() {
        if output.chunks.len() > MAX_GRAPH_CHUNKS {
            return Err(Error::Invalid(format!(
                "a graph asks the model once per chunk and this run has {} of them (the limit is {MAX_GRAPH_CHUNKS}): index fewer or smaller sources",
                output.chunks.len()
            )));
        }
        let extractor = GatewayExtractor::new(
            app,
            asker(&person),
            endpoint,
            format!(
                "the graph endpoint {endpoint} is not available to the person who asked for this index: it was removed, or their access to it was taken away"
            ),
        );
        for row in &output.chunks {
            let found = extractor.extract(&row.chunk.text).await?;
            for (name, kind) in &found.entities {
                output.graph.push(GraphRecord::Node {
                    source_id: row.chunk.source_id.clone(),
                    path: row.chunk.path.clone(),
                    chunk_id: row.chunk.chunk_id.clone(),
                    node_id: node_id(name),
                    kind: kind.clone(),
                    name: name.clone(),
                });
            }
            for (src, rel, dst) in &found.relations {
                output.graph.push(GraphRecord::Edge {
                    source_id: row.chunk.source_id.clone(),
                    path: row.chunk.path.clone(),
                    chunk_id: row.chunk.chunk_id.clone(),
                    src: node_id(src),
                    rel: rel.clone(),
                    dst: node_id(dst),
                });
            }
        }
    }

    let (org_id, source_ids) = index_scope(app, &task.kb_id, &source_ids).await?;
    let mut uow = Uow::begin(app).await?;
    let task_state: Option<(String, String)> =
        sqlx::query_as("SELECT state, worker_id FROM kb_index_runs WHERE run_id = $1")
            .bind(&task.run_id)
            .fetch_optional(&mut *uow.tx)
            .await?;
    if task_state
        .as_ref()
        .is_none_or(|(state, worker)| state != "processing" || worker != &task.worker_id)
    {
        return Ok(());
    }
    for (source_id, path, _) in store::state_hashes(&mut uow.tx, &task.kb_id).await? {
        if source_ids.contains(&source_id) && !seen.contains(&(source_id.clone(), path.clone())) {
            delete_document(&mut uow.tx, &task.kb_id, &source_id, &path).await?;
        }
    }
    for doc in &output.documents {
        let key = (doc.source_id.clone(), doc.path.clone());
        if !changed.contains(&key) {
            continue;
        }
        delete_document(&mut uow.tx, &task.kb_id, &doc.source_id, &doc.path).await?;
        sqlx::query(
            "INSERT INTO kb_state (kb_id, source_id, path, content_hash, indexed_ms) \
             VALUES ($1, $2, $3, $4, $5)",
        )
        .bind(&task.kb_id)
        .bind(&doc.source_id)
        .bind(&doc.path)
        .bind(&doc.content_hash)
        .bind(now_ms())
        .execute(&mut *uow.tx)
        .await?;
    }
    for row in &output.chunks {
        sqlx::query(
            "INSERT INTO kb_chunks \
             (kb_id, chunk_id, source_id, source_kind, path, section, title, text, tokens, embedding, content_hash) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11)",
        )
        .bind(&task.kb_id)
        .bind(&row.chunk.chunk_id)
        .bind(&row.chunk.source_id)
        .bind(&row.chunk.source_kind)
        .bind(&row.chunk.path)
        .bind(&row.chunk.section)
        .bind(&row.chunk.title)
        .bind(&row.chunk.text)
        .bind(serde_json::to_string(&row.chunk.tokens).map_err(|e| Error::Internal(e.to_string()))?)
        .bind(&row.chunk.embedding)
        .bind(&row.content_hash)
        .execute(&mut *uow.tx)
        .await?;
    }
    for row in &output.outlines {
        sqlx::query(
            "INSERT INTO kb_outline \
             (kb_id, source_id, path, node_id, parent_id, title, level, text, content_hash) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)",
        )
        .bind(&task.kb_id)
        .bind(&row.source_id)
        .bind(&row.path)
        .bind(&row.node_id)
        .bind(&row.parent_id)
        .bind(&row.title)
        .bind(i64::try_from(row.level).unwrap_or(i64::MAX))
        .bind(&row.text)
        .bind(&row.content_hash)
        .execute(&mut *uow.tx)
        .await?;
    }
    for row in &output.graph {
        match row {
            GraphRecord::Node {
                source_id,
                path,
                chunk_id,
                node_id,
                kind,
                name,
            } => {
                sqlx::query(
                    "INSERT INTO kb_graph_nodes (kb_id, source_id, path, chunk_id, node_id, kind, name) \
                     VALUES ($1, $2, $3, $4, $5, $6, $7)",
                )
                .bind(&task.kb_id)
                .bind(source_id)
                .bind(path)
                .bind(chunk_id)
                .bind(node_id)
                .bind(kind)
                .bind(name)
                .execute(&mut *uow.tx)
                .await?;
            }
            GraphRecord::Edge {
                source_id,
                path,
                chunk_id,
                src,
                rel,
                dst,
            } => {
                sqlx::query(
                    "INSERT INTO kb_graph_edges (kb_id, source_id, path, chunk_id, src, rel, dst) \
                     VALUES ($1, $2, $3, $4, $5, $6, $7)",
                )
                .bind(&task.kb_id)
                .bind(source_id)
                .bind(path)
                .bind(chunk_id)
                .bind(src)
                .bind(rel)
                .bind(dst)
                .execute(&mut *uow.tx)
                .await?;
            }
        }
    }
    if vectors != (old_size, old_model) {
        store::set_vector_info(&mut *uow.tx, &task.kb_id, vectors.0, &vectors.1).await?;
    }
    sqlx::query(
        "UPDATE kb_index_runs SET state = 'succeeded', worker_id = '', lease_until = 0, error = '', updated_ms = $2, left_out = $3 \
         WHERE run_id = $1",
    )
    .bind(&task.run_id)
    .bind(now_ms())
    .bind(serde_json::to_string(&output.left_out).map_err(|e| Error::Internal(e.to_string()))?)
    .execute(&mut *uow.tx)
    .await?;
    uow.audit(
        &org_id,
        &Who::system(&task.requested_by),
        "knowledge.index",
        &format!("knowledge base {}", task.kb_id),
        "ok",
    )
    .await?;
    uow.commit().await
}

async fn finish_failed(app: &App, task: &IndexTask, detail: &str) -> Result<()> {
    let row = sqlx::query("SELECT org_id FROM securables WHERE id = $1")
        .bind(&task.kb_id)
        .fetch_optional(app.db.pool())
        .await?;
    let Some(row) = row else { return Ok(()) };
    let org: String = sqlx::Row::try_get(&row, "org_id")?;
    let mut uow = Uow::begin(app).await?;
    let updated = sqlx::query(
        "UPDATE kb_index_runs SET state = 'failed', worker_id = '', lease_until = 0, error = $3, updated_ms = $4 \
         WHERE run_id = $1 AND state = 'processing' AND worker_id = $2",
    )
    .bind(&task.run_id)
    .bind(&task.worker_id)
    .bind(detail.chars().take(1000).collect::<String>())
    .bind(now_ms())
    .execute(&mut *uow.tx)
    .await?;
    if updated.rows_affected() == 0 {
        return Ok(());
    }
    uow.audit(
        &org,
        &Who::system(&task.requested_by),
        "knowledge.index",
        &format!("knowledge base {}", task.kb_id),
        "failed",
    )
    .await?;
    uow.commit().await
}

async fn index_scope(
    app: &App,
    kb_id: &str,
    source_ids: &HashSet<String>,
) -> Result<(String, HashSet<String>)> {
    let row = sqlx::query(
        "SELECT org_id, workspace_id FROM securables WHERE id = $1 AND kind = 'knowledge_base' AND state = 'active'",
    )
    .bind(kb_id)
    .fetch_optional(app.db.pool())
    .await?
    .ok_or_else(|| Error::NotFound("not found".into()))?;
    let org_id: String = row.try_get("org_id")?;
    let workspace_id: String = row.try_get("workspace_id")?;
    for source_id in source_ids {
        let same_workspace: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM securables WHERE id = $1 AND workspace_id = $2 AND state = 'active' AND kind IN ('volume', 'table')",
        )
        .bind(source_id)
        .bind(&workspace_id)
        .fetch_one(app.db.pool())
        .await?;
        if same_workspace != 1 {
            return Err(Error::NotFound("not found".into()));
        }
    }
    Ok((org_id, source_ids.clone()))
}

async fn delete_document(
    conn: &mut sqlx::AnyConnection,
    kb_id: &str,
    source_id: &str,
    path: &str,
) -> Result<()> {
    for table in [
        "kb_chunks",
        "kb_outline",
        "kb_graph_nodes",
        "kb_graph_edges",
        "kb_state",
    ] {
        sqlx::query(sqlx::AssertSqlSafe(format!(
            "DELETE FROM {table} WHERE kb_id = $1 AND source_id = $2 AND path = $3"
        )))
        .bind(kb_id)
        .bind(source_id)
        .bind(path)
        .execute(&mut *conn)
        .await?;
    }
    Ok(())
}

fn run_source_ids(spec: &Value) -> HashSet<String> {
    ["inputs", "reads"]
        .into_iter()
        .flat_map(|key| spec[key].as_array().into_iter().flatten())
        .filter_map(|row| row["id"].as_str().map(str::to_owned))
        .collect()
}

async fn read_output(app: &App, folder: &str, run_id: &str, name: &str) -> Result<Vec<u8>> {
    let path = format!("runs/{run_id}/{name}");
    let (mut file, size) = app
        .places
        .open(folder, &path)
        .await
        .map_err(|_| Error::Unavailable("the indexing output is unavailable".into()))?;
    let size = usize::try_from(size).unwrap_or(usize::MAX);
    if size > OUTPUT_FILE_LIMIT {
        return Err(Error::Invalid("the indexing output is too large".into()));
    }
    let mut bytes = Vec::with_capacity(size);
    while let Some(next) = file.next().await {
        let chunk =
            next.map_err(|_| Error::Unavailable("the indexing output could not be read".into()))?;
        if bytes.len().saturating_add(chunk.len()) > OUTPUT_FILE_LIMIT {
            return Err(Error::Invalid("the indexing output is too large".into()));
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok(bytes)
}

fn parse_output(
    chunks: &[u8],
    outline: &[u8],
    source_ids: &HashSet<String>,
) -> Result<IndexedOutput> {
    let records: Vec<OutputRecord> = parse_jsonl(chunks)?;
    let outlines: Vec<OutlineRecord> = parse_jsonl(outline)?;
    let mut documents = Vec::new();
    let mut document_keys = HashSet::new();
    let mut left_out: Vec<LeftOut> = Vec::new();
    let mut indexed_chunks = Vec::new();
    let mut chunk_keys = HashSet::new();
    for record in records {
        match record {
            OutputRecord::Skipped {
                source_id,
                source_kind,
                path,
                content_hash,
                reason,
            } => {
                if !source_ids.contains(&source_id)
                    || !matches!(source_kind.as_str(), "volume" | "table")
                    || !safe_output_path(&path)
                    || !valid_hash(&content_hash)
                    || reason.is_empty()
                    || reason.chars().count() > 200
                    || reason.chars().any(char::is_control)
                    || left_out.len() >= MAX_LEFT_OUT
                    || left_out
                        .iter()
                        .any(|file| file.source_id == source_id && file.path == path)
                {
                    return Err(Error::Invalid("the indexing output is invalid".into()));
                }
                left_out.push(LeftOut {
                    source_id,
                    path,
                    content_hash,
                    reason,
                });
            }
            OutputRecord::Document {
                source_id,
                source_kind,
                path,
                content_hash,
            } => {
                if !source_ids.contains(&source_id)
                    || !matches!(source_kind.as_str(), "volume" | "table")
                    || !safe_output_path(&path)
                    || !valid_hash(&content_hash)
                    || !document_keys.insert((source_id.clone(), path.clone()))
                    || left_out
                        .iter()
                        .any(|file| file.source_id == source_id && file.path == path)
                {
                    return Err(Error::Invalid("the indexing output is invalid".into()));
                }
                documents.push(Document {
                    source_id,
                    path,
                    content_hash,
                });
            }
            OutputRecord::Chunk {
                source_id,
                source_kind,
                path,
                chunk_id,
                section,
                title,
                text,
                tokens,
                content_hash,
            } => {
                if !source_ids.contains(&source_id)
                    || !matches!(source_kind.as_str(), "volume" | "table")
                    || !safe_output_path(&path)
                    || chunk_id.is_empty()
                    || section.is_empty()
                    || text.len() > 16_000
                    || tokens.len() > 10_000
                    || !valid_hash(&content_hash)
                    || !chunk_keys.insert((source_id.clone(), path.clone(), chunk_id.clone()))
                {
                    return Err(Error::Invalid("the indexing output is invalid".into()));
                }
                indexed_chunks.push(IndexedChunk {
                    chunk: Chunk {
                        chunk_id,
                        source_id,
                        source_kind,
                        path,
                        section,
                        title,
                        text,
                        tokens,
                        embedding: Vec::new(),
                    },
                    content_hash,
                });
            }
        }
    }
    let document_hashes: HashMap<_, _> = documents
        .iter()
        .map(|doc| {
            (
                (doc.source_id.clone(), doc.path.clone()),
                doc.content_hash.as_str(),
            )
        })
        .collect();
    if documents.len() > MAX_CHUNKS
        || indexed_chunks.len() > MAX_CHUNKS
        || indexed_chunks.iter().any(|chunk| {
            document_hashes.get(&(chunk.chunk.source_id.clone(), chunk.chunk.path.clone()))
                != Some(&chunk.content_hash.as_str())
        })
    {
        return Err(Error::Invalid("the indexing output is invalid".into()));
    }
    let mut outline_keys = HashSet::new();
    for row in &outlines {
        if !document_keys.contains(&(row.source_id.clone(), row.path.clone()))
            || document_hashes.get(&(row.source_id.clone(), row.path.clone()))
                != Some(&row.content_hash.as_str())
            || row.level == 0
            || row.node_id.is_empty()
            || row.title.len() > 1000
            || row.text.len() > OUTPUT_FILE_LIMIT
            || !valid_hash(&row.content_hash)
            || !outline_keys.insert((row.source_id.clone(), row.path.clone(), row.node_id.clone()))
        {
            return Err(Error::Invalid("the indexing output is invalid".into()));
        }
    }
    Ok(IndexedOutput {
        left_out,
        documents,
        chunks: indexed_chunks,
        outlines,
        graph: Vec::new(),
    })
}

fn parse_jsonl<T: DeserializeOwned>(bytes: &[u8]) -> Result<Vec<T>> {
    let text = std::str::from_utf8(bytes)
        .map_err(|_| Error::Invalid("the indexing output is not valid UTF-8".into()))?;
    text.lines()
        .filter(|line| !line.trim().is_empty())
        .map(|line| {
            serde_json::from_str(line)
                .map_err(|_| Error::Invalid("the indexing output is invalid".into()))
        })
        .collect()
}

fn safe_output_path(path: &str) -> bool {
    !path.is_empty()
        && path.len() <= 2048
        && !path.starts_with('/')
        && !path.contains('\\')
        && !path.chars().any(char::is_control)
        && !path
            .split('/')
            .any(|part| part.is_empty() || part == "." || part == "..")
}

fn valid_hash(hash: &str) -> bool {
    hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn token_score_ignores_duplicate_query_words() {
        let query = tokens("policy policy");
        assert_eq!(query, vec!["policy"]);
        assert_eq!(term_score(&query, &tokens("policy applies")), 1.0);
    }

    #[test]
    fn cosine_handles_bad_stored_vectors() {
        assert_eq!(cosine(&[1.0], &[]), 0.0);
        assert_eq!(cosine(&[0.0], &[1.0]), 0.0);
    }

    #[test]
    fn empty_documents_are_indexed_without_chunks() {
        let output = parse_output(
            br#"{"type":"document","source_id":"volume","source_kind":"volume","path":"empty.md","content_hash":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"}"#,
            b"",
            &HashSet::from(["volume".to_owned()]),
        )
        .unwrap();
        assert_eq!(output.documents.len(), 1);
        assert!(output.chunks.is_empty());
    }

    #[test]
    fn output_records_must_match_their_document_hash() {
        let chunks = br#"{"type":"document","source_id":"volume","source_kind":"volume","path":"policy.md","content_hash":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"}
{"type":"chunk","source_id":"volume","source_kind":"volume","path":"policy.md","chunk_id":"chunk","section":"section","title":"Policy","text":"policy","tokens":["policy"],"content_hash":"bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb"}"#;
        assert!(parse_output(chunks, b"", &HashSet::from(["volume".to_owned()])).is_err());
    }

    #[tokio::test]
    async fn search_records_one_trace_with_its_result_count() {
        #[derive(Default)]
        struct RecordingSink(
            std::sync::Mutex<Vec<(String, String, String, String, usize, String)>>,
        );

        #[async_trait]
        impl TraceSink for RecordingSink {
            async fn record_search(
                &self,
                ws: &str,
                kb_id: &str,
                caller: &str,
                query: &str,
                result_count: usize,
                strategy: &str,
            ) -> Result<()> {
                self.0.lock().unwrap().push((
                    ws.to_owned(),
                    kb_id.to_owned(),
                    caller.to_owned(),
                    query.to_owned(),
                    result_count,
                    strategy.to_owned(),
                ));
                Ok(())
            }
        }

        let sink = RecordingSink::default();
        let response = finish_search(
            &sink,
            "workspace",
            "knowledge-base",
            "person",
            "policy",
            "hybrid",
            ["first", "second"]
                .into_iter()
                .map(|text| {
                    KnowledgeMatch::Passage(Passage {
                        text: text.into(),
                        source: "source".into(),
                        path: "path".into(),
                        section: String::new(),
                        score: 1.0,
                        strategy: "hybrid".into(),
                    })
                })
                .collect(),
        )
        .await
        .unwrap();
        assert_eq!(
            *sink.0.lock().unwrap(),
            vec![(
                "workspace".into(),
                "knowledge-base".into(),
                "person".into(),
                "policy".into(),
                2,
                "hybrid".into()
            )]
        );
        assert_eq!(response.items.len(), 2);
        assert!(!response.trace_id.is_empty());
    }
}

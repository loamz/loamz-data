import { BookOpen, Loader2, Plus } from "lucide-react";
import { useEffect, useState } from "react";
import * as api from "@/api";
import { AccessList } from "@/components/AccessList";
import { Button, Checkbox, Dialog, DialogContent, DialogFooter, Input, Page, PageEmpty, Select, Tabs, TabsContent, TabsList, TabsTrigger, Textarea } from "@/design";
import { useLoad } from "@/hooks";
import { go } from "@/route";
import { foldersFromFiles } from "./paths";
import { indexLabel, isBusy, lastIndexed, leftOut, mayChange, needsRebuild, POLL_MS, refreshLine, refreshText, stateText } from "./state";

const refreshModes = ["manual", "on_change"] as const satisfies readonly api.KnowledgeRefresh[];
const strategies = ["hybrid", "tree", "graph"] as const;
type Strategy = typeof strategies[number];
const explain: Record<Strategy, string> = {
  hybrid: "Combines keyword and semantic search. Good when exact terms and similar meaning both matter.",
  tree: "Uses a document's headings and sections. Good for navigating long structured documents.",
  graph: "Reads entities and how they relate out of each passage with a chat model. Good for questions spanning related facts.",
};

async function list(ws: string): Promise<api.Knowledge[]> {
  const hits = await api.search(ws, { kind: "knowledge_base" as api.Kind });
  const found = await Promise.all(hits.map((hit) => api.knowledge(ws, hit.id).then((k) => ({ ...k, name: hit.path || hit.name }), () => null)));
  return found.filter((k): k is api.Knowledge => k !== null);
}
/** The knowledge base as the server describes it, with where it sits (the permissions tab needs its schema). */
async function detail(ws: string, id: string): Promise<{ k: api.Knowledge; parent_id?: string }> {
  const [k, item] = await Promise.all([api.knowledge(ws, id), api.get(ws, id)]);
  return { k, parent_id: item.parent_id };
}
function StateMark({ state }: { state: api.KnowledgeState }) {
  if (state === "indexing") return <Loader2 className="icon-free size-3.5 shrink-0 animate-spin text-accent" role="img" aria-label={stateText[state]} />;
  const tone = state === "ready" ? "bg-success" : state === "failed" ? "bg-danger" : "bg-muted/50";
  return <span role="img" aria-label={stateText[state]} className={`inline-block size-2.5 shrink-0 rounded-full ${tone}`} />;
}
function State({ loading, error, children }: { loading: boolean; error?: api.ApiError; children: React.ReactNode }) {
  if (loading) return <p className="p-4 text-sm text-muted">Loading…</p>;
  if (error) return <p className="p-4 text-sm text-danger" role="alert">{error.status === 404 ? "You can’t see this knowledge base, or it no longer exists." : error.message}</p>;
  return <>{children}</>;
}

export function Knowledge({ ws, id }: { ws: string; id: string | null }) {
  return id ? <KnowledgeDetail key={id} ws={ws} id={id} /> : <KnowledgeList ws={ws} />;
}
function KnowledgeList({ ws }: { ws: string }) {
  const loaded = useLoad(() => list(ws), ws);
  const [creating, setCreating] = useState(false);
  const busy = loaded.data?.some(isBusy);
  useEffect(() => { if (!busy) return; const t = setInterval(loaded.reload, POLL_MS); return () => clearInterval(t); }, [busy, loaded.reload]);
  return <Page title="Knowledge" actions={<Button variant="primary" onClick={() => setCreating(true)}><Plus /> Create</Button>}>
    <State loading={loaded.loading && !loaded.data} error={loaded.error}>
      {!loaded.data?.length ? <PageEmpty icon={BookOpen} title="No knowledge bases yet">Create one from your files or tables.</PageEmpty> :
        <div className="overflow-x-auto"><table className="w-full text-left text-sm"><thead className="text-muted"><tr><th className="p-2">Name</th><th className="p-2">State</th><th className="p-2">Strategies</th><th className="p-2">Documents</th><th className="p-2">Chunks</th><th className="p-2">Last indexed</th></tr></thead><tbody>
          {loaded.data.map((item) => <tr key={item.id} className="border-t border-border"><td className="p-2"><Button variant="ghost" onClick={() => go({ screen: "knowledge", ws, id: item.id })}>{item.name}</Button></td><td className="p-2"><span className="inline-flex items-center gap-2"><StateMark state={item.state} />{stateText[item.state]}</span></td><td className="p-2">{item.strategies.join(", ")}</td><td className="p-2">{item.documents.toLocaleString()}</td><td className="p-2">{item.chunks.toLocaleString()}</td><td className="p-2">{lastIndexed(item)}</td></tr>)}
        </tbody></table></div>}
    </State>
    <CreateKnowledge ws={ws} open={creating} onClose={() => setCreating(false)} onCreated={() => { setCreating(false); loaded.reload(); }} />
  </Page>;
}

type Choice = { value: string; label: string; id?: string };
function CreateKnowledge({ ws, open, onClose, onCreated }: { ws: string; open: boolean; onClose: () => void; onCreated: () => void }) {
  const [schemas, setSchemas] = useState<Choice[]>([]), [sources, setSources] = useState<Choice[]>([]), [models, setModels] = useState<{ id: string; kind: string }[]>([]);
  const [schema, setSchema] = useState(""), [name, setName] = useState(""), [description, setDescription] = useState("");
  const [sourceKind, setSourceKind] = useState<"volume" | "table">("volume"), [source, setSource] = useState(""), [folder, setFolder] = useState(""), [globs, setGlobs] = useState("**/*.md"), [textColumn, setTextColumn] = useState(""), [idColumn, setIdColumn] = useState("");
  const [added, setAdded] = useState<api.KnowledgeSource[]>([]), [selected, setSelected] = useState<Strategy[]>(["tree"]), [embedding, setEmbedding] = useState(""), [extractor, setExtractor] = useState(""), [refresh, setRefresh] = useState<api.KnowledgeRefresh>("manual");
  const [error, setError] = useState(""), [busy, setBusy] = useState(false), [loading, setLoading] = useState(false);
  const [folders, setFolders] = useState<Choice[]>([]), [columns, setColumns] = useState<Choice[]>([]), [sourceLoading, setSourceLoading] = useState(false);
  useEffect(() => { if (!open) return; let live = true; setLoading(true); setError("");
    Promise.all([api.search(ws, { kind: "schema" }), api.search(ws, { kind: "volume" }), api.search(ws, { kind: "table" }), api.knowledgeModels(ws).catch(() => ({ data: [] }))]).then(([sc, volumes, tables, endpoints]) => { if (!live) return; setSchemas(sc.map((s) => ({ value: s.id, label: s.path || s.name }))); setSources([...volumes, ...tables].map((s) => ({ value: s.path || s.name, label: `${s.path || s.name} (${s.kind})`, id: s.id }))); setModels(endpoints.data); }, (e: Error) => { if (live) setError(e.message); }).finally(() => { if (live) setLoading(false); }); return () => { live = false; };
  }, [open, ws]);
  useEffect(() => {
    setFolder(""); setTextColumn(""); setIdColumn(""); setFolders([]); setColumns([]);
    if (!open || !source) return;
    const sourceId = sources.find((item) => item.value === source)?.id;
    if (!sourceId) return;
    let live = true; setSourceLoading(true);
    const request = sourceKind === "volume" ? api.files(ws, sourceId).then((files) => {
      if (live) setFolders(foldersFromFiles(files).map((path) => ({ value: path, label: path })));
    }) : api.tableInfo(ws, sourceId).then((table) => { if (live) setColumns(table.columns.map((column) => ({ value: column.name, label: column.name }))); });
    request.catch((e: Error) => { if (live) setError(e.message); }).finally(() => { if (live) setSourceLoading(false); });
    return () => { live = false; };
  }, [open, source, sourceKind, sources, ws]);
  function addSource() {
    if (!source || (sourceKind === "table" && (!textColumn.trim() || !idColumn.trim()))) { setError("Choose a source and the required table columns."); return; }
    setAdded([...added, sourceKind === "volume" ? { kind: "volume", path: `${source}${folder.trim() ? `/${folder.trim().replace(/^\/+|\/+$/g, "")}` : ""}`, globs: globs.split(",").map((s) => s.trim()).filter(Boolean) } : { kind: "table", path: source, text_column: textColumn.trim(), id_column: idColumn.trim() }]); setSource(""); setError("");
  }
  async function create() {
    if (!schema || !name.trim() || !added.length || !selected.length || (selected.includes("hybrid") && !embedding) || (selected.includes("graph") && !extractor)) { setError("Choose a schema, name, source, strategies and their required endpoints."); return; }
    const definition: api.KnowledgeDefinition = { description: description.trim(), sources: added, strategies: selected.map((s) => s === "hybrid" ? { kind: s, chunk: { size: 800, overlap: 100 } } : s === "graph" ? { kind: s, extractor } : { kind: s }), refresh: { mode: refresh }, ...(selected.includes("hybrid") ? { embedding } : {}) };
    setBusy(true); setError(""); try { await api.createKnowledge(ws, schema, name.trim(), definition); onCreated(); } catch (e) { setError((e as Error).message); } finally { setBusy(false); }
  }
  return <Dialog open={open} onOpenChange={(v) => { if (!v) onClose(); }}><DialogContent title="Create knowledge base" description="Choose the sources and search strategies for this knowledge base.">
    <div className="flex max-h-96 flex-col gap-3 overflow-y-auto p-1 text-sm">
      {loading && <p>Loading choices…</p>}{error && <p className="text-danger" role="alert">{error}</p>}
      <label>Schema<Select aria-label="Schema" value={schema} onValueChange={setSchema} options={schemas} /></label>
      <label>Name<Input value={name} onChange={(e) => setName(e.target.value)} /></label><label>Description<Input value={description} onChange={(e) => setDescription(e.target.value)} /></label>
      <h3 className="font-medium">Sources</h3><Select aria-label="Source type" value={sourceKind} onValueChange={(v) => { setSourceKind(v as "volume" | "table"); setSource(""); }} options={[{ value: "volume", label: "Volume folder" }, { value: "table", label: "Table" }]} />
      <Select aria-label="Source" value={source} onValueChange={setSource} options={sources.filter((s) => s.label.endsWith(`(${sourceKind})`))} placeholder={`Choose a ${sourceKind}`} />
      {sourceKind === "volume" ? <><label>Folder<Select aria-label="Folder" value={folder || "/"} onValueChange={(v) => setFolder(v === "/" ? "" : v)} options={[{ value: "/", label: "Volume root" }, ...folders]} disabled={sourceLoading || !source} /></label><label>Globs (comma separated)<Input value={globs} onChange={(e) => setGlobs(e.target.value)} /></label></> : <><label>Text column<Select aria-label="Text column" value={textColumn} onValueChange={setTextColumn} options={columns} disabled={sourceLoading || !source} /></label><label>ID column<Select aria-label="ID column" value={idColumn} onValueChange={setIdColumn} options={columns} disabled={sourceLoading || !source} /></label></>}
      <Button variant="secondary" onClick={addSource}>Add source</Button>{added.map((s, i) => <div key={`${s.path}-${i}`} className="flex items-center justify-between gap-2"><span>{s.path}</span><Button variant="ghost" onClick={() => setAdded(added.filter((_, n) => n !== i))}>Remove</Button></div>)}
      <h3 className="font-medium">Strategies</h3>{strategies.map((s) => <div key={s} className="flex flex-col gap-1"><Checkbox label={s} checked={selected.includes(s)} onChange={(e) => setSelected(e.target.checked ? [...selected, s] : selected.filter((v) => v !== s))} /><p className="text-muted">{explain[s]}</p></div>)}
      {selected.includes("hybrid") && <ModelChoice label="Embedding model" kind="embedding" models={models} value={embedding} onChange={setEmbedding} />}
      {selected.includes("graph") && <ModelChoice label="Graph model" kind="chat" models={models} value={extractor} onChange={setExtractor} />}
      <label>Refresh<Select aria-label="Refresh" value={refresh} onValueChange={(v) => setRefresh(v as api.KnowledgeRefresh)} options={refreshModes.map((m) => ({ value: m, label: refreshText[m] }))} /></label>
    </div><DialogFooter><Button variant="secondary" onClick={onClose}>Cancel</Button><Button variant="primary" onClick={() => void create()} disabled={busy || loading}>{busy ? "Creating…" : "Create"}</Button></DialogFooter>
  </DialogContent></Dialog>;
}

/** A gateway endpoint of one kind, among those the person may use. With none, the way to get one is said instead of an empty menu. */
function ModelChoice({ label, kind, models, value, onChange }: { label: string; kind: string; models: { id: string; kind: string }[]; value: string; onChange: (v: string) => void }) {
  const options = models.filter((m) => m.kind === kind).map((m) => ({ value: m.id, label: m.id }));
  if (!options.length) return <p className="text-muted">{label}: you can use no {kind} endpoint yet. A workspace admin adds one in the AI gateway and gives you access.</p>;
  return <label>{label}<Select aria-label={label} value={value} onValueChange={onChange} options={options} /></label>;
}

/** The files the newest index did not take, and why: a knowledge base is never shown as complete when part of its folder is missing. */
function LeftOut({ k }: { k: api.Knowledge }) {
  const { count, files, more } = leftOut(k);
  if (!count) return null;
  return <div role="status" className="flex flex-col gap-1"><p>{count.toLocaleString()} {count === 1 ? "file was" : "files were"} left out of this index:</p>
    <ul className="flex flex-col gap-0.5 text-muted">{files.map((f) => <li key={f.path}>{f.path}: {f.reason}</li>)}{more > 0 && <li>and {more.toLocaleString()} more</li>}</ul></div>;
}

function KnowledgeDetail({ ws, id }: { ws: string; id: string }) {
  const loaded = useLoad(() => detail(ws, id), `${ws}-${id}`);
  const [error, setError] = useState(""), [busy, setBusy] = useState(false);
  const [query, setQuery] = useState(""), [strategy, setStrategy] = useState("auto"), [results, setResults] = useState<api.KnowledgeResult[] | null>(null), [compare, setCompare] = useState(false);
  const [path, setPath] = useState(""), [outline, setOutline] = useState<{ node_id: string; title: string; level: number }[]>([]), [section, setSection] = useState("");
  const k = loaded.data?.k;
  const indexing = k ? isBusy(k) : false;
  useEffect(() => { if (!indexing) return; const t = setInterval(loaded.reload, POLL_MS); return () => clearInterval(t); }, [indexing, loaded.reload]);
  async function action(fn: () => Promise<void>) { setBusy(true); setError(""); try { await fn(); } catch (e) { setError((e as Error).message); } finally { setBusy(false); } }
  async function openFile(result: api.KnowledgeResult) {
    const found = (await api.search(ws, { kind: "volume" })).find((s) => s.path === result.source);
    if (!found) { setError("The source file is not available to you."); return; }
    const blob = await api.download(ws, found.id, result.path);
    const url = URL.createObjectURL(blob); const link = document.createElement("a"); link.href = url; link.download = result.path.split("/").pop() || "download"; link.click(); setTimeout(() => URL.revokeObjectURL(url), 1000);
  }
  const index = (rebuild: boolean) => void action(async () => { await api.knowledgeIndex(ws, id, rebuild); loaded.reload(); });
  return <Page title={k?.name ?? "Knowledge base"} onBack={() => go({ screen: "knowledge", ws, id: null })}>
    <State loading={loaded.loading && !loaded.data} error={loaded.error}>{k && <div className="flex flex-col gap-3">
      {error && <p role="alert" className="text-sm text-danger">{error}</p>}
      <Tabs defaultValue="index"><div className="overflow-x-auto"><TabsList variant="line"><TabsTrigger value="index">Index</TabsTrigger>{mayChange(k) && <TabsTrigger value="sources">Sources</TabsTrigger>}<TabsTrigger value="strategies">Strategies</TabsTrigger><TabsTrigger value="search">Search</TabsTrigger><TabsTrigger value="outline">Outline</TabsTrigger><TabsTrigger value="permissions">Permissions</TabsTrigger></TabsList></div>
        <TabsContent value="index"><div className="flex flex-col items-start gap-3 p-2 text-sm">
          <p className="inline-flex items-center gap-2"><StateMark state={k.state} />{stateText[k.state]}</p>
          <p>{k.documents.toLocaleString()} documents · {k.chunks.toLocaleString()} chunks · last indexed {lastIndexed(k)}</p>
          {k.last_run?.error && <p role="alert" className="text-danger">{k.last_run.error}</p>}
          <LeftOut k={k} />
          {refreshLine(k) && <p className="text-muted">{refreshLine(k)}{k.refresh.note ? ` ${k.refresh.note[0].toUpperCase()}${k.refresh.note.slice(1)}.` : ""}</p>}
          {mayChange(k) && <div className="flex flex-wrap gap-2"><Button variant="primary" disabled={busy || indexing} onClick={() => index(false)}>{indexing ? "Indexing…" : indexLabel(k)}</Button>{needsRebuild(k) && <Button variant="secondary" disabled={busy || indexing} onClick={() => index(true)}>Rebuild</Button>}{k.last_run && <Button variant="secondary" onClick={() => go({ screen: "run", ws, id: k.last_run!.run_id })}>View run</Button>}</div>}
        </div></TabsContent>
        {k.definition && <TabsContent value="sources"><div className="flex flex-col gap-2 p-2 text-sm">{k.definition.sources.map((s) => <div key={s.path} className="flex flex-col"><span>{s.path}</span><span className="text-muted">{s.kind === "volume" ? `Files matching ${s.globs.join(", ")}` : `Table text in ${s.text_column}, rows named by ${s.id_column}`}</span></div>)}</div></TabsContent>}
        <TabsContent value="strategies"><div className="flex flex-col gap-3 p-2 text-sm">{strategies.filter((s) => k.strategies.includes(s)).map((s) => { const def = k.definition?.strategies.find((d) => d.kind === s); return <div key={s} className="flex flex-col"><span className="font-medium">{s}</span><span className="text-muted">{explain[s]}</span>{s === "hybrid" && k.definition?.embedding && <span>Embedding model: {k.definition.embedding}{def?.kind === "hybrid" ? ` · chunks of ${def.chunk.size} characters, ${def.chunk.overlap} overlapping` : ""}</span>}{def?.kind === "graph" && <span>Graph model: {def.extractor}</span>}</div>; })}</div></TabsContent>
        <TabsContent value="search"><div className="flex flex-col gap-3 p-2 text-sm"><label>Question<Textarea value={query} onChange={(e) => setQuery(e.target.value)} /></label><Select aria-label="Search strategy" value={strategy} onValueChange={setStrategy} options={["auto", ...strategies].map((s) => ({ value: s, label: s }))} /><div className="flex flex-wrap gap-2"><Button variant="primary" disabled={busy || !query.trim()} onClick={() => void action(async () => { setCompare(false); setResults((await api.knowledgeSearch(ws, id, query, strategy)).items); })}>Search</Button><Button variant="secondary" disabled={busy || !query.trim()} onClick={() => void action(async () => { setCompare(true); const all = await Promise.all(strategies.map(async (s) => (await api.knowledgeSearch(ws, id, query, s)).items)); setResults(all.flat()); })}>Compare strategies</Button></div>
          {results && !results.length && <p className="text-muted">No results found.</p>}{results && (compare ? strategies : [""]).map((group) => <div key={group} className="flex flex-col gap-2">{group && <h3 className="font-medium">{group}</h3>}{results.filter((r) => !group || r.strategy === group).map((r, i) => <article key={`${r.source}-${r.path}-${i}`} className="rounded-md border border-border p-3"><p>{r.text}</p><p className="text-muted">{r.source} · {r.section || "No section"} · {r.strategy} · {r.score.toFixed(2)}</p><Button variant="ghost" onClick={() => void action(() => openFile(r))}>{r.path}</Button></article>)}</div>)}
        </div></TabsContent>
        <TabsContent value="outline"><div className="flex flex-col items-start gap-3 p-2 text-sm"><label className="w-full">Document path<Input value={path} onChange={(e) => setPath(e.target.value)} /></label><Button variant="primary" disabled={!path.trim() || busy} onClick={() => void action(async () => { setSection(""); setOutline((await api.knowledgeOutline(ws, id, path)).items); })}>Load outline</Button>{outline.map((node) => <Button key={node.node_id} variant="ghost" onClick={() => void action(async () => setSection((await api.knowledgeSection(ws, id, path, node.node_id)).text))}>{node.level > 1 ? "— " : ""}{node.title}</Button>)}{section && <p className="whitespace-pre-wrap">{section}</p>}</div></TabsContent>
        <TabsContent value="permissions"><AccessList ws={ws} id={id} parent={loaded.data?.parent_id} /></TabsContent>
      </Tabs>
    </div>}</State>
  </Page>;
}

import { BookOpen, Plus } from "lucide-react";
import { useEffect, useState } from "react";
import * as api from "@/api";
import { AccessList } from "@/components/AccessList";
import { Button, Checkbox, Dialog, DialogContent, DialogFooter, Input, Page, PageEmpty, Select, Tabs, TabsContent, TabsList, TabsTrigger, Textarea } from "@/design";
import { useLoad } from "@/hooks";
import { go } from "@/route";
import { foldersFromFiles } from "./paths";

type KnowledgeItem = { id: string; name: string; parent_id?: string; definition: api.KnowledgeDefinition; indexed_ms: number | null; size_bytes: number | null; state: string };
const strategies = ["hybrid", "tree", "graph"] as const;
type Strategy = typeof strategies[number];
const explain: Record<Strategy, string> = {
  hybrid: "Combines keyword and semantic search. Good when exact terms and similar meaning both matter.",
  tree: "Uses a document's headings and sections. Good for navigating long structured documents.",
  graph: "Connects entities and their relationships. Good for questions spanning related facts.",
};
const emptyDefinition: api.KnowledgeDefinition = { description: "", sources: [], strategies: [], refresh: { mode: "manual" } };

async function list(ws: string): Promise<KnowledgeItem[]> {
  const hits = await api.search(ws, { kind: "knowledge_base" as api.Kind });
  return hits.map((hit) => ({ id: hit.id, name: hit.path || hit.name, parent_id: hit.parent_id, definition: emptyDefinition, indexed_ms: null, size_bytes: null, state: "Unknown" }));
}
async function detail(ws: string, id: string): Promise<KnowledgeItem> {
  const item = await api.get(ws, id);
  return { id: item.id, name: item.name, parent_id: item.parent_id, definition: emptyDefinition, indexed_ms: null, size_bytes: null, state: "Unknown" };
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
  return <Page title="Knowledge" actions={<Button variant="primary" onClick={() => setCreating(true)}><Plus /> Create</Button>}>
    <State loading={loaded.loading} error={loaded.error}>
      {!loaded.data?.length ? <PageEmpty icon={BookOpen} title="No knowledge bases yet">Create one from your files or tables.</PageEmpty> :
        <div className="overflow-x-auto"><table className="w-full text-left text-sm"><thead className="text-muted"><tr><th className="p-2">Name</th><th className="p-2">Sources</th><th className="p-2">Strategies</th><th className="p-2">Last indexed</th><th className="p-2">Size</th><th className="p-2">State</th></tr></thead><tbody>
          {loaded.data.map((item) => <tr key={item.id} className="border-t border-border"><td className="p-2"><Button variant="ghost" onClick={() => go({ screen: "knowledge", ws, id: item.id })}>{item.name}</Button></td><td className="p-2">—</td><td className="p-2">{item.definition.strategies.map((s) => s.kind).join(", ") || "—"}</td><td className="p-2">{item.indexed_ms ? new Date(item.indexed_ms).toLocaleString() : "—"}</td><td className="p-2">{item.size_bytes === null ? "—" : `${item.size_bytes.toLocaleString()} B`}</td><td className="p-2">{item.state}</td></tr>)}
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
  const [added, setAdded] = useState<api.KnowledgeSource[]>([]), [selected, setSelected] = useState<Strategy[]>(["tree"]), [embedding, setEmbedding] = useState(""), [extractor, setExtractor] = useState("");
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
    const definition: api.KnowledgeDefinition = { description: description.trim(), sources: added, strategies: selected.map((s) => s === "hybrid" ? { kind: s, embedding, chunk: { size: 800, overlap: 100 } } : s === "graph" ? { kind: s, extractor } : { kind: s }), refresh: { mode: "manual" } };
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
      {selected.includes("hybrid") && <label>Embedding endpoint<Select aria-label="Embedding endpoint" value={embedding} onValueChange={setEmbedding} options={models.filter((m) => m.kind === "embedding").map((m) => ({ value: m.id, label: m.id }))} /></label>}
      {selected.includes("graph") && <label>Extractor endpoint<Select aria-label="Extractor endpoint" value={extractor} onValueChange={setExtractor} options={models.filter((m) => m.kind === "chat").map((m) => ({ value: m.id, label: m.id }))} /></label>}
    </div><DialogFooter><Button variant="secondary" onClick={onClose}>Cancel</Button><Button variant="primary" onClick={() => void create()} disabled={busy || loading}>{busy ? "Creating…" : "Create"}</Button></DialogFooter>
  </DialogContent></Dialog>;
}

function KnowledgeDetail({ ws, id }: { ws: string; id: string }) {
  const loaded = useLoad(() => detail(ws, id), `${ws}-${id}`);
  const [error, setError] = useState(""), [busy, setBusy] = useState(false), [run, setRun] = useState<api.Run | null>(null);
  const [query, setQuery] = useState(""), [strategy, setStrategy] = useState("auto"), [results, setResults] = useState<api.KnowledgeResult[] | null>(null), [compare, setCompare] = useState(false);
  const [path, setPath] = useState(""), [outline, setOutline] = useState<{ node_id: string; title: string; level: number }[]>([]), [section, setSection] = useState("");
  async function action(fn: () => Promise<void>) { setBusy(true); setError(""); try { await fn(); } catch (e) { setError((e as Error).message); } finally { setBusy(false); } }
  async function openFile(result: api.KnowledgeResult) {
    const found = (await api.search(ws, { kind: "volume" })).find((s) => s.path === result.source);
    if (!found) { setError("The source file is not available to you."); return; }
    const blob = await api.download(ws, found.id, result.path);
    const url = URL.createObjectURL(blob); const link = document.createElement("a"); link.href = url; link.download = result.path.split("/").pop() || "download"; link.click(); setTimeout(() => URL.revokeObjectURL(url), 1000);
  }
  return <Page title={loaded.data?.name ?? "Knowledge base"} onBack={() => go({ screen: "knowledge", ws, id: null })}>
    <State loading={loaded.loading} error={loaded.error}>{loaded.data && <div className="flex flex-col gap-3">
      {error && <p role="alert" className="text-sm text-danger">{error}</p>}
      <Tabs defaultValue="sources"><div className="overflow-x-auto"><TabsList variant="line"><TabsTrigger value="sources">Sources</TabsTrigger><TabsTrigger value="strategies">Strategies</TabsTrigger><TabsTrigger value="index">Index</TabsTrigger><TabsTrigger value="search">Search</TabsTrigger><TabsTrigger value="outline">Outline</TabsTrigger><TabsTrigger value="permissions">Permissions</TabsTrigger></TabsList></div>
        <TabsContent value="sources"><div className="flex flex-col gap-3 p-2"><p className="text-sm text-muted">Source details and editing will be available when the definition API is ready.</p></div></TabsContent>
        <TabsContent value="strategies"><div className="flex flex-col gap-3 p-2 text-sm"><p className="text-muted">Strategy details will be available when the definition API is ready.</p></div></TabsContent>
        <TabsContent value="index"><div className="flex flex-col items-start gap-3 p-2 text-sm"><p>State: {run?.state ?? loaded.data.state}</p>{run && <p>Run: {run.state}{run.error ? ` · ${run.error}` : ""}</p>}<p className="text-muted">Per-file progress and errors are available when the indexing service reports them.</p><Button variant="primary" disabled={busy} onClick={() => void action(async () => { setRun(await api.knowledgeIndex(ws, id)); })}>{loaded.data.indexed_ms ? "Re-index" : "Index now"}</Button>{run && <Button variant="secondary" onClick={() => go({ screen: "run", ws, id: run.id })}>View run</Button>}</div></TabsContent>
        <TabsContent value="search"><div className="flex flex-col gap-3 p-2 text-sm"><label>Question<Textarea value={query} onChange={(e) => setQuery(e.target.value)} /></label><Select aria-label="Search strategy" value={strategy} onValueChange={setStrategy} options={["auto", ...strategies].map((s) => ({ value: s, label: s }))} /><div className="flex flex-wrap gap-2"><Button variant="primary" disabled={busy || !query.trim()} onClick={() => void action(async () => { setCompare(false); setResults((await api.knowledgeSearch(ws, id, query, strategy)).items); })}>Search</Button><Button variant="secondary" disabled={busy || !query.trim()} onClick={() => void action(async () => { setCompare(true); const all = await Promise.all(strategies.map(async (s) => (await api.knowledgeSearch(ws, id, query, s)).items)); setResults(all.flat()); })}>Compare strategies</Button></div>
          {results && !results.length && <p className="text-muted">No results found.</p>}{results && (compare ? strategies : [""]).map((group) => <div key={group} className="flex flex-col gap-2">{group && <h3 className="font-medium">{group}</h3>}{results.filter((r) => !group || r.strategy === group).map((r, i) => <article key={`${r.source}-${r.path}-${i}`} className="rounded-md border border-border p-3"><p>{r.text}</p><p className="text-muted">{r.source} · {r.section || "No section"} · {r.strategy} · {r.score.toFixed(2)}</p><Button variant="ghost" onClick={() => void action(() => openFile(r))}>{r.path}</Button></article>)}</div>)}
        </div></TabsContent>
        <TabsContent value="outline"><div className="flex flex-col items-start gap-3 p-2 text-sm"><label className="w-full">Document path<Input value={path} onChange={(e) => setPath(e.target.value)} /></label><Button variant="primary" disabled={!path.trim() || busy} onClick={() => void action(async () => { setSection(""); setOutline((await api.knowledgeOutline(ws, id, path)).items); })}>Load outline</Button>{outline.map((node) => <Button key={node.node_id} variant="ghost" onClick={() => void action(async () => setSection((await api.knowledgeSection(ws, id, path, node.node_id)).text))}>{node.level > 1 ? "— " : ""}{node.title}</Button>)}{section && <p className="whitespace-pre-wrap">{section}</p>}</div></TabsContent>
        <TabsContent value="permissions"><AccessList ws={ws} id={id} parent={loaded.data.parent_id} /></TabsContent>
      </Tabs>
    </div>}</State>
  </Page>;
}

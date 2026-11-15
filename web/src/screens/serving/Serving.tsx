import { Cpu, Plus } from "lucide-react";
import { useEffect, useState } from "react";
import { Body, Button, DataTable, Dialog, DialogContent, DialogFooter, Input, ObjectHeader, Select, Tabs, TabsContent, TabsList, TabsTrigger, Textarea, toast, type Column } from "@/design";
import * as api from "@/api";
import { AccessList } from "@/components/AccessList";
import { PreviewPermissions } from "@/components/serving/PreviewPermissions";
import { useLoad } from "@/hooks";
import { go } from "@/route";
import * as preview from "@/mocks/serving";
import { invocationSample } from "./sample";

const message = (error: api.ApiError) => error.status === 404 ? "You can't see this endpoint, or it is no longer available." : error.message;
const call = async <T,>(mocked: () => T, real: () => Promise<T>): Promise<T> => preview.mock() ? mocked() : real();

function Create({ ws, close, done }: { ws: string; close: () => void; done: () => void }) {
  const schemas = useLoad(() => preview.mock() ? Promise.resolve([] as api.SearchHit[]) : api.search(ws, { kind: "schema" }), ws);
  const models = useLoad(() => preview.mock() ? Promise.resolve([] as api.SearchHit[]) : api.search(ws, { kind: "model" }), ws);
  const computes = useLoad(() => preview.mock() ? Promise.resolve([] as api.Compute[]) : api.computeTargets(ws), ws);
  const [name, setName] = useState(""); const [schema, setSchema] = useState(""); const [model, setModel] = useState("");
  const [version, setVersion] = useState("champion"); const [versionKind, setVersionKind] = useState("alias"); const [compute, setCompute] = useState(""); const [memory, setMemory] = useState("1024");
  const [idle, setIdle] = useState("15"); const [instances, setInstances] = useState("0"); const [busy, setBusy] = useState(false);
  const save = async () => {
    const definition: api.ServingDefinition = { model, ...(versionKind === "alias" ? { alias: version } : { version }), compute: compute || null, memory_mb: Number(memory), cpu_millis: 1000, idle_minutes: Number(idle), min_instances: Number(instances), env: {} };
    setBusy(true);
    try { if (preview.mock()) preview.addEndpoint(name, definition); else await api.createServing(ws, schema, name, definition); done(); }
    catch (e) { toast.error("Could not create endpoint", (e as Error).message); } finally { setBusy(false); }
  };
  return <Dialog open onOpenChange={(open) => !open && close()}><DialogContent title="Create serving endpoint" description="Serve a registered model on workspace compute." className="max-h-full overflow-y-auto">
    <div className="flex flex-col gap-3">
      <Input aria-label="Name" placeholder="Endpoint name" value={name} onChange={(e) => setName(e.target.value)} />
      <Select aria-label="Schema" value={schema} onValueChange={setSchema} options={preview.mock() ? [{ value: "preview-schema", label: "sales.main" }] : (schemas.data ?? []).map((s) => ({ value: s.id, label: s.path || s.name }))} placeholder="Choose schema" />
      <Select aria-label="Model" value={model} onValueChange={setModel} options={preview.mock() ? [{ value: "sales.main.demand", label: "sales.main.demand" }] : (models.data ?? []).map((s) => ({ value: s.path, label: s.path || s.name }))} placeholder="Choose registered model" />
      {(schemas.error || models.error || computes.error) && <p className="text-sm text-danger">Could not load catalog or compute choices.</p>}
      <Select aria-label="Version or alias" value={versionKind} onValueChange={setVersionKind} options={[{ value: "alias", label: "Alias" }, { value: "version", label: "Version" }]} />
      <Input aria-label="Model version or alias" placeholder="Model version or alias" value={version} onChange={(e) => setVersion(e.target.value)} />
      <Select aria-label="Compute" value={compute} onValueChange={setCompute} options={preview.mock() ? [{ value: "machine", label: "machine" }] : (computes.data ?? []).map((c) => ({ value: c.name, label: c.name }))} placeholder="Choose compute" />
      <label className="text-sm">Memory (MiB)<Input type="number" min="1" value={memory} onChange={(e) => setMemory(e.target.value)} /></label>
      <label className="text-sm">Idle minutes<Input type="number" min="1" value={idle} onChange={(e) => setIdle(e.target.value)} /></label>
      <Select aria-label="Minimum instances" value={instances} onValueChange={setInstances} options={[{ value: "0", label: "Scale to zero" }, { value: "1", label: "Keep one instance" }]} />
      <DialogFooter><Button variant="secondary" onClick={close}>Cancel</Button><Button variant="primary" disabled={busy || !name || (!schema || !model)} onClick={() => void save()}>Create</Button></DialogFooter>
    </div></DialogContent></Dialog>;
}

export function Serving({ ws, id }: { ws: string; id: string | null }) {
  const [making, setMaking] = useState(false);
  const loaded = useLoad(() => call(() => ({ items: preview.endpoints }), () => api.servingList(ws)), ws);
  if (id) return <Detail ws={ws} id={id} />;
  const columns: Column<api.ServingEndpoint>[] = [
    { key: "name", header: "Name", width: "fill", cell: (e) => e.name },
    { key: "model", header: "Model", cell: (e) => `${e.model} · ${e.version}` },
    { key: "state", header: "State", cell: (e) => <span className="inline-flex items-center gap-2"><span className={`size-2 rounded-full ${e.state === "ready" ? "bg-success" : e.state === "failed" ? "bg-danger" : "bg-muted"}`} />{e.state}</span> },
    { key: "requests", header: "Requests (24 h)", cell: (e) => e.requests_24h }, { key: "p95", header: "p95", cell: (e) => e.p95_ms === null ? "—" : `${e.p95_ms} ms` },
    { key: "actions", header: "", cell: (e) => <span onClick={(event) => event.stopPropagation()}><Button variant="secondary" size="sm" onClick={() => void power(e)}>{e.state === "ready" ? "Stop" : "Start"}</Button></span> },
  ];
  const power = async (e: api.ServingEndpoint) => { try { if (preview.mock()) { e.state = e.state === "ready" ? "stopped" : "ready"; e.replicas = e.state === "ready" ? 1 : 0; } else await api.servingPower(ws, e.id, e.state !== "ready"); loaded.reload(); } catch (err) { toast.error("Could not change endpoint", (err as Error).message); } };
  return <Body><ObjectHeader title="Serving" icon={Cpu} actions={<Button variant="primary" onClick={() => setMaking(true)}><Plus /> Create endpoint</Button>} />
    {loaded.loading ? <p className="text-sm text-muted">Loading endpoints…</p> : loaded.error ? <p className="text-sm text-danger">{message(loaded.error)}</p> : <DataTable columns={columns} rows={loaded.data?.items ?? []} rowKey={(e) => e.id} onOpen={(e) => go({ screen: "serving", ws, id: e.id })} empty="No serving endpoints yet." />}
    {making && <Create ws={ws} close={() => setMaking(false)} done={() => { setMaking(false); loaded.reload(); }} />}</Body>;
}

function Detail({ ws, id }: { ws: string; id: string }) {
  const loaded = useLoad(() => call(() => { const e = preview.endpoints.find((v) => v.id === id); if (!e) throw new api.ApiError(404, "Not found"); return e; }, async () => { const [endpoint, item] = await Promise.all([api.servingGet(ws, id), api.get(ws, id)]); return { ...endpoint, id, name: item.name, parent_id: item.parent_id }; }), `${ws}:${id}`);
  const [body, setBody] = useState('{"dataframe_records": []}'); const [result, setResult] = useState(""); const [busy, setBusy] = useState(false);
  useEffect(() => { if (loaded.data) setBody(JSON.stringify(invocationSample(loaded.data.signature), null, 2)); }, [loaded.data]);
  const logs = useLoad(() => call(() => ({ lines: ["Model loaded and waiting for requests."] }), () => api.servingLogs(ws, id)), `${ws}:${id}:logs`);
  if (loaded.error) return <Body><p className="text-sm text-danger">{message(loaded.error)}</p></Body>;
  if (!loaded.data) return <Body><p className="text-sm text-muted">Loading endpoint…</p></Body>;
  const endpoint = loaded.data;
  const send = async () => { let input: object; try { input = JSON.parse(body) as object; if (!input || typeof input !== "object" || Array.isArray(input)) throw new Error(); } catch { toast.error("Enter a JSON object"); return; }
    setBusy(true); const start = performance.now(); try { const response = await call(() => preview.previewInvoke(id), () => api.servingInvoke(ws, id, input)); setResult(`${JSON.stringify(response, null, 2)}\n\n${Math.round(performance.now() - start)} ms`); if (preview.mock()) loaded.reload(); } catch (e) { toast.error("Invocation failed", (e as Error).message); } finally { setBusy(false); } };
  return <Body><ObjectHeader icon={Cpu} title={endpoint.name} /><Tabs defaultValue="overview"><TabsList variant="line"><TabsTrigger value="overview">Overview</TabsTrigger><TabsTrigger value="logs">Logs</TabsTrigger><TabsTrigger value="usage">Usage</TabsTrigger><TabsTrigger value="permissions">Permissions</TabsTrigger></TabsList>
    <TabsContent value="overview"><div className="flex flex-col gap-3 text-sm"><p>State: {endpoint.state} · Replicas: {endpoint.replicas} · Requests: {endpoint.requests_24h} · Errors: {endpoint.errors_24h}</p><p>Last request: {endpoint.last_request_ms ? new Date(endpoint.last_request_ms).toLocaleString() : "Never"}</p>{endpoint.error && <p className="text-danger">{endpoint.error}</p>}{endpoint.state === "stopped" && <p>The endpoint wakes on the first call. Starting can take up to 60 seconds.</p>}<h3 className="font-medium">Try it</h3><Textarea aria-label="Invocation JSON" value={body} onChange={(e) => setBody(e.target.value)} rows={8} /><div><Button variant="primary" disabled={busy} onClick={() => void send()}>Send</Button></div>{result && <pre className="overflow-auto whitespace-pre-wrap">{result}</pre>}</div></TabsContent>
    <TabsContent value="logs"><div className="flex flex-col gap-3"><Button variant="secondary" onClick={logs.reload}>Refresh</Button>{logs.loading ? "Loading logs…" : logs.error ? message(logs.error) : <pre className="whitespace-pre-wrap">{logs.data?.lines.join("\n") || "No logs yet."}</pre>}</div></TabsContent>
    <TabsContent value="usage">{preview.mock() ? <div className="flex flex-col gap-2 text-sm"><p className="text-muted">Preview usage</p>{preview.previewCalls(id).length ? preview.previewCalls(id).map((row, index) => <p key={index}>{new Date(row.at).toLocaleDateString()} · {row.person} · {row.latency} ms</p>) : <p>No calls yet.</p>}</div> : <p className="text-sm text-muted">{endpoint.requests_24h} calls and {endpoint.errors_24h} errors in the last 24 hours. Daily and per-person usage is not available from this contract yet.</p>}</TabsContent>
    <TabsContent value="permissions">{preview.mock() ? <PreviewPermissions id={id} /> : <AccessList ws={ws} id={id} kind={"endpoint" as api.Kind} parent={endpoint.parent_id} />}</TabsContent>
  </Tabs></Body>;
}

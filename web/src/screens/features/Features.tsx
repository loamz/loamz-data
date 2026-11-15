import { Table2, Plus } from "lucide-react";
import { useState } from "react";
import { Body, Button, Checkbox, DataTable, Dialog, DialogContent, DialogFooter, Input, ObjectHeader, Select, Tabs, TabsContent, TabsList, TabsTrigger, Textarea, toast, type Column } from "@/design";
import * as api from "@/api";
import { AccessList } from "@/components/AccessList";
import { PreviewPermissions } from "@/components/serving/PreviewPermissions";
import { useLoad } from "@/hooks";
import { go } from "@/route";
import * as preview from "@/mocks/serving";

type View = { id: string; name: string; parent_id: string; definition?: api.FeatureDefinition };
function Create({ ws, close, done }: { ws: string; close: () => void; done: () => void }) {
  const schemas = useLoad(() => preview.mock() ? Promise.resolve([] as api.SearchHit[]) : api.search(ws, { kind: "schema" }), ws);
  const tables = useLoad(() => preview.mock() ? Promise.resolve([] as api.SearchHit[]) : api.search(ws, { kind: "table" }), ws);
  const [name, setName] = useState(""); const [schema, setSchema] = useState(""); const [source, setSource] = useState(""); const [timestamp, setTimestamp] = useState("");
  const [entity, setEntity] = useState(""); const [key, setKey] = useState(""); const [entityType, setEntityType] = useState("string");
  const [feature, setFeature] = useState(""); const [featureType, setFeatureType] = useState("string");
  const [extraEntities, setExtraEntities] = useState<api.FeatureDefinition["entities"]>([]); const [extraFeatures, setExtraFeatures] = useState<api.FeatureDefinition["features"]>([]); const [ttl, setTtl] = useState(""); const [online, setOnline] = useState(false); const [busy, setBusy] = useState(false);
  const save = async () => { const definition: api.FeatureDefinition = { entities: [...extraEntities, { name: entity, key, type: entityType }], source, timestamp, features: [...extraFeatures, { name: feature, type: featureType, description: "" }], ttl_hours: ttl ? Number(ttl) : null, online };
    setBusy(true); try { if (preview.mock()) preview.addFeature(name, definition); else await api.createFeature(ws, schema, name, definition); done(); } catch (e) { toast.error("Could not create feature view", (e as Error).message); } finally { setBusy(false); } };
  const types = ["string", "integer", "number", "boolean"].map((v) => ({ value: v, label: v }));
  return <Dialog open onOpenChange={(open) => !open && close()}><DialogContent title="Create feature view" description="Define features from a table." className="max-h-full overflow-y-auto"><div className="flex flex-col gap-3">
    <Input aria-label="Name" placeholder="Feature view name" value={name} onChange={(e) => setName(e.target.value)} />
    <Select aria-label="Schema" value={schema} onValueChange={setSchema} options={preview.mock() ? [{ value: "preview-schema", label: "sales.main" }] : (schemas.data ?? []).map((s) => ({ value: s.id, label: s.path || s.name }))} placeholder="Choose schema" />
    <Select aria-label="Source table" value={source} onValueChange={setSource} options={preview.mock() ? [{ value: "sales.main.customers", label: "sales.main.customers" }] : (tables.data ?? []).map((s) => ({ value: s.path, label: s.path || s.name }))} placeholder="Choose source table" />
    {(schemas.error || tables.error) && <p className="text-sm text-danger">Could not load catalog choices.</p>}
    <Input aria-label="Timestamp column" placeholder="Timestamp column" value={timestamp} onChange={(e) => setTimestamp(e.target.value)} />
    <Input aria-label="Entity name" placeholder="Entity name" value={entity} onChange={(e) => setEntity(e.target.value)} /><Input aria-label="Entity key" placeholder="Entity key column" value={key} onChange={(e) => setKey(e.target.value)} /><Select aria-label="Entity type" value={entityType} onValueChange={setEntityType} options={types} />
    <div className="flex flex-wrap gap-2">{extraEntities.map((v, i) => <Button key={`${v.name}-${i}`} variant="secondary" size="sm" onClick={() => setExtraEntities((items) => items.filter((_, n) => n !== i))}>Remove {v.name}</Button>)}<Button variant="secondary" size="sm" disabled={!entity || !key} onClick={() => { setExtraEntities((items) => [...items, { name: entity, key, type: entityType }]); setEntity(""); setKey(""); }}>Add another entity</Button></div>
    <Input aria-label="Feature name" placeholder="Feature column" value={feature} onChange={(e) => setFeature(e.target.value)} /><Select aria-label="Feature type" value={featureType} onValueChange={setFeatureType} options={types} />
    <div className="flex flex-wrap gap-2">{extraFeatures.map((v, i) => <Button key={`${v.name}-${i}`} variant="secondary" size="sm" onClick={() => setExtraFeatures((items) => items.filter((_, n) => n !== i))}>Remove {v.name}</Button>)}<Button variant="secondary" size="sm" disabled={!feature} onClick={() => { setExtraFeatures((items) => [...items, { name: feature, type: featureType, description: "" }]); setFeature(""); }}>Add another feature</Button></div>
    <Input aria-label="TTL hours" type="number" min="1" placeholder="TTL hours (optional)" value={ttl} onChange={(e) => setTtl(e.target.value)} /><Checkbox label="Online" checked={online} onChange={(e) => setOnline(e.target.checked)} />
    <DialogFooter><Button variant="secondary" onClick={close}>Cancel</Button><Button variant="primary" disabled={busy || !name || !entity || !key || !feature || !timestamp || (!schema || !source)} onClick={() => void save()}>Create</Button></DialogFooter>
  </div></DialogContent></Dialog>;
}
export function Features({ ws, id }: { ws: string; id: string | null }) {
  const [making, setMaking] = useState(false);
  const loaded = useLoad(async (): Promise<View[]> => preview.mock() ? preview.featureViews : api.search(ws, { kind: "feature_view" as api.Kind }), ws);
  if (id) return <Detail ws={ws} id={id} />;
  const columns: Column<View>[] = [{ key: "name", header: "Name", width: "fill", cell: (v) => v.name }, { key: "source", header: "Source", cell: (v) => v.definition?.source ?? "—" }, { key: "online", header: "Online", cell: (v) => v.definition ? (v.definition.online ? "Yes" : "No") : "—" }];
  return <Body><ObjectHeader title="Features" icon={Table2} actions={<Button variant="primary" onClick={() => setMaking(true)}><Plus /> Create feature view</Button>} />
    {loaded.loading ? <p className="text-sm text-muted">Loading feature views…</p> : loaded.error ? <p className="text-sm text-danger">{loaded.error.status === 404 ? "You can't see feature views here." : loaded.error.message}</p> : <DataTable columns={columns} rows={loaded.data ?? []} rowKey={(v) => v.id} onOpen={(v) => go({ screen: "features", ws, id: v.id })} empty="No feature views yet." />}
    {making && <Create ws={ws} close={() => setMaking(false)} done={() => { setMaking(false); loaded.reload(); }} />}</Body>;
}
function Detail({ ws, id }: { ws: string; id: string }) {
  const loaded = useLoad(async (): Promise<View> => { if (preview.mock()) { const v = preview.featureViews.find((x) => x.id === id); if (!v) throw new api.ApiError(404, "Not found"); return v; } const [item, matches] = await Promise.all([api.get(ws, id), api.search(ws, { kind: "feature_view" as api.Kind })]); return { ...item, name: matches.find((v) => v.id === id)?.path || item.name }; }, `${ws}:${id}`);
  const source = useLoad(async () => { const path = loaded.data?.definition?.source; if (!path || preview.mock()) return null; return (await api.search(ws, { kind: "table", q: path })).find((v) => v.path === path) ?? null; }, `${ws}:${loaded.data?.definition?.source ?? "none"}`);
  const [history, setHistory] = useState(() => preview.previewHistory(id));
  const [keys, setKeys] = useState('[{}]'); const [result, setResult] = useState(""); const [busy, setBusy] = useState(false);
  if (loaded.error) return <Body><p className="text-sm text-danger">{loaded.error.status === 404 ? "You can't see this feature view, or it is no longer available." : loaded.error.message}</p></Body>;
  if (!loaded.data) return <Body><p className="text-sm text-muted">Loading feature view…</p></Body>;
  const view = loaded.data; const d = view.definition;
  const materialize = async () => { try { if (preview.mock()) { preview.previewMaterialize(id); setHistory(preview.previewHistory(id)); } else await api.materializeFeature(ws, id); toast.success("Materialization requested", "The run was queued."); } catch (e) { toast.error("Could not materialize", (e as Error).message); } };
  const query = async () => { let entities: object[]; try { entities = JSON.parse(keys) as object[]; if (!Array.isArray(entities) || entities.some((v) => !v || typeof v !== "object" || Array.isArray(v))) throw new Error(); } catch { toast.error("Enter a JSON array of entity objects"); return; }
    setBusy(true); try { const rows = preview.mock() ? { rows: entities.map((entity) => ({ ...entity, orders: 4 })) } : await api.onlineFeatures(ws, [view.name], entities); setResult(JSON.stringify(rows.rows, null, 2)); } catch (e) { toast.error("Could not read online features", (e as Error).message); } finally { setBusy(false); } };
  return <Body><ObjectHeader title={view.name} icon={Table2} /><Tabs defaultValue="schema"><TabsList variant="line"><TabsTrigger value="schema">Schema</TabsTrigger><TabsTrigger value="source">Source</TabsTrigger><TabsTrigger value="materialization">Materialization</TabsTrigger><TabsTrigger value="preview">Preview</TabsTrigger><TabsTrigger value="permissions">Permissions</TabsTrigger><TabsTrigger value="lineage">Lineage</TabsTrigger></TabsList>
    <TabsContent value="schema">{d ? <div className="text-sm"><p>Entities: {d.entities.map((e) => `${e.name} (${e.key}, ${e.type})`).join(", ")}</p><p>Features: {d.features.map((f) => `${f.name} (${f.type})`).join(", ")}</p><p>TTL: {d.ttl_hours ? `${d.ttl_hours} hours` : "None"} · Online: {d.online ? "Yes" : "No"}</p></div> : <p className="text-sm text-muted">The feature definition is not available from the server yet.</p>}</TabsContent>
    <TabsContent value="source"><div className="flex flex-col gap-2 text-sm">{d ? <><p>Source: {d.source} · Timestamp: {d.timestamp}</p>{source.data && <div><Button variant="secondary" onClick={() => go({ screen: "catalog", ws, id: source.data!.id })}>Open source table</Button></div>}</> : <p>Source details are not available from the server yet.</p>}</div></TabsContent>
    <TabsContent value="materialization"><div className="flex flex-col gap-3"><div><Button variant="primary" onClick={() => void materialize()}>Materialize now</Button></div>{preview.mock() ? <div className="flex flex-col gap-2 text-sm"><p className="text-muted">Preview history</p>{history.length ? history.map((row, index) => <p key={index}>{new Date(row.at).toLocaleString()} · {row.state} · {row.files} files</p>) : <p>No materializations yet.</p>}</div> : <p className="text-sm text-muted">Materialization history is not available from the server yet.</p>}</div></TabsContent>
    <TabsContent value="preview"><div className="flex flex-col gap-3"><p className="text-sm text-muted">Enter entity keys as a JSON array.</p><Textarea aria-label="Entity keys" rows={5} value={keys} onChange={(e) => setKeys(e.target.value)} /><div><Button variant="primary" disabled={busy} onClick={() => void query()}>Preview</Button></div>{result && <pre className="overflow-auto">{result}</pre>}</div></TabsContent>
    <TabsContent value="permissions">{preview.mock() ? <PreviewPermissions id={id} /> : <AccessList ws={ws} id={id} kind={"feature_view" as api.Kind} parent={view.parent_id} />}</TabsContent><TabsContent value="lineage"><p className="text-sm text-muted">{preview.mock() && d ? `Preview lineage: ${d.source} → ${view.name}` : "Lineage is not available yet."}</p></TabsContent>
  </Tabs></Body>;
}

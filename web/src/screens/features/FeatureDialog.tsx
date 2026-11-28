import { Plus, X } from "lucide-react";
import { useEffect, useState, type ReactNode } from "react";
import * as api from "@/api";
import { Button, Checkbox, Dialog, DialogContent, DialogFooter, Input, Select, toast } from "@/design";
import { buildDefinition, emptyDraft, isKey, isTime, typeOf, type Draft, type SourceColumn } from "./definition";

interface Choices {
  schemas: { value: string; label: string }[];
  tables: { value: string; label: string; id: string }[];
  connections: { value: string; label: string }[];
}

function Field({ label, hint, children }: { label: string; hint?: string; children: ReactNode }) {
  return (
    <div className="flex flex-col gap-1">
      <span className="text-xs font-medium">{label}</span>
      {children}
      {hint && <span className="text-xs text-muted">{hint}</span>}
    </div>
  );
}

const options = (columns: SourceColumn[], keep: (c: SourceColumn) => boolean) => columns.filter(keep).map((c) => ({ value: c.name, label: `${c.name} (${c.type})` }));

/** Create a feature view: the schema and name, the source table, its entity keys, timestamp and features, and whether it is online. */
export function FeatureDialog({ ws, open, onOpenChange, onDone }: { ws: string; open: boolean; onOpenChange: (open: boolean) => void; onDone: (created: string) => void }) {
  const [draft, setDraft] = useState<Draft>(emptyDraft);
  const [schema, setSchema] = useState("");
  const [name, setName] = useState("");
  const [choices, setChoices] = useState<Choices>({ schemas: [], tables: [], connections: [] });
  const [columns, setColumns] = useState<SourceColumn[]>([]);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  const set = (patch: Partial<Draft>) => setDraft((d) => ({ ...d, ...patch }));

  useEffect(() => {
    if (!open) return;
    setDraft(emptyDraft);
    setSchema("");
    setName("");
    setColumns([]);
    setError("");
    let live = true;
    setLoading(true);
    Promise.all([api.search(ws, { kind: "schema" }), api.search(ws, { kind: "table" }), api.connections(ws).catch(() => [] as api.Connection[])])
      .then(
        ([schemas, tables, connections]) => {
          if (!live) return;
          setChoices({
            schemas: schemas.map((s) => ({ value: s.id, label: s.path || s.name })),
            tables: tables.map((t) => ({ value: t.path || t.name, label: t.path || t.name, id: t.id })),
            connections: connections.map((c) => ({ value: c.name, label: c.name })),
          });
        },
        (e: Error) => live && setError(e.message),
      )
      .finally(() => live && setLoading(false));
    return () => {
      live = false;
    };
  }, [open, ws]);

  const table = choices.tables.find((t) => t.value === draft.source)?.id;
  useEffect(() => {
    if (!table) return;
    let live = true;
    setColumns([]);
    api.tableInfo(ws, table).then(
      (info) => live && setColumns(info.columns.map((c) => ({ name: c.name, type: typeof c.type === "string" ? c.type : "nested" }))),
      (e: Error) => live && setError(e.message),
    );
    return () => {
      live = false;
    };
  }, [ws, table]);

  async function save() {
    const built = buildDefinition(draft, columns);
    if (!built.ok) return setError(built.error);
    if (!schema || !name.trim()) return setError("Choose the schema and give the view a name.");
    setBusy(true);
    setError("");
    try {
      const created = await api.createFeature(ws, schema, name.trim(), built.definition);
      toast.success(`Created ${name.trim()}`);
      onOpenChange(false);
      onDone(created.id);
    } catch (e) {
      setError((e as Error).message);
    } finally {
      setBusy(false);
    }
  }

  const keys = options(columns, (c) => isKey(c.type));
  const times = options(columns, (c) => isTime(c.type));
  const values = options(columns, (c) => typeOf(c.type) !== null);

  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogContent title="Create feature view" description="Features are columns of one table, looked up by their entity keys and time." className="max-w-xl">
        <form
          noValidate
          className="flex flex-col gap-3 px-0.5 pb-0.5"
          onSubmit={(e) => {
            e.preventDefault();
            void save();
          }}
        >
          {error && <p role="alert" className="text-sm text-danger">{error}</p>}
          <div className="grid gap-3 sm:grid-cols-2">
            <Field label="Schema">
              <Select aria-label="Schema" value={schema} onValueChange={setSchema} options={choices.schemas} placeholder={loading ? "Loading…" : "Choose a schema"} />
            </Field>
            <Field label="Name">
              <Input aria-label="Name" value={name} onChange={(e) => setName(e.target.value)} placeholder="user_stats" autoComplete="off" />
            </Field>
          </div>
          <div className="grid gap-3 sm:grid-cols-2">
            <Field label="Source table" hint={!loading && choices.tables.length === 0 ? "No table is visible to you in this workspace yet." : undefined}>
              <Select aria-label="Source table" value={draft.source} onValueChange={(source) => set({ source, timestamp: "", entities: [{ name: "", key: "" }], features: [{ name: "", description: "" }] })} options={choices.tables} placeholder={loading ? "Loading…" : "Choose a table"} />
            </Field>
            <Field label="Timestamp column">
              <Select aria-label="Timestamp column" value={draft.timestamp} onValueChange={(timestamp) => set({ timestamp })} options={times} placeholder="Choose a column" disabled={columns.length === 0} />
            </Field>
          </div>
          <Field label="Entity keys">
            <div className="flex flex-col gap-2">
              {draft.entities.map((entity, i) => (
                <div key={i} className="flex items-center gap-2">
                  <Select aria-label={`Entity ${i + 1} key`} className="flex-1" value={entity.key} onValueChange={(key) => set({ entities: draft.entities.map((e, n) => (n === i ? { ...e, key } : e)) })} options={keys} placeholder="Key column" disabled={columns.length === 0} />
                  <Input aria-label={`Entity ${i + 1} name`} className="flex-1" value={entity.name} onChange={(e) => set({ entities: draft.entities.map((x, n) => (n === i ? { ...x, name: e.target.value } : x)) })} placeholder="Name (the column's, if empty)" autoComplete="off" />
                  <Button type="button" variant="ghost" size="icon-sm" aria-label={`Remove entity ${i + 1}`} disabled={draft.entities.length === 1} onClick={() => set({ entities: draft.entities.filter((_, n) => n !== i) })}>
                    <X />
                  </Button>
                </div>
              ))}
              {draft.entities.length < 4 && (
                <div>
                  <Button type="button" variant="secondary" size="sm" onClick={() => set({ entities: [...draft.entities, { name: "", key: "" }] })}>
                    <Plus /> Add a key
                  </Button>
                </div>
              )}
            </div>
          </Field>
          <Field label="Features">
            <div className="flex flex-col gap-2">
              {draft.features.map((feature, i) => (
                <div key={i} className="flex items-center gap-2">
                  <Select aria-label={`Feature ${i + 1}`} className="flex-1" value={feature.name} onValueChange={(column) => set({ features: draft.features.map((f, n) => (n === i ? { ...f, name: column } : f)) })} options={values} placeholder="Column" disabled={columns.length === 0} />
                  <Input aria-label={`Feature ${i + 1} description`} className="flex-1" value={feature.description} onChange={(e) => set({ features: draft.features.map((f, n) => (n === i ? { ...f, description: e.target.value } : f)) })} placeholder="Description" autoComplete="off" />
                  <Button type="button" variant="ghost" size="icon-sm" aria-label={`Remove feature ${i + 1}`} disabled={draft.features.length === 1} onClick={() => set({ features: draft.features.filter((_, n) => n !== i) })}>
                    <X />
                  </Button>
                </div>
              ))}
              <div>
                <Button type="button" variant="secondary" size="sm" onClick={() => set({ features: [...draft.features, { name: "", description: "" }] })}>
                  <Plus /> Add a feature
                </Button>
              </div>
            </div>
          </Field>
          <Field label="Time to live (hours)" hint="Values older than this are not given out. Empty: no limit.">
            <Input aria-label="Time to live in hours" type="number" min="1" step="1" value={draft.ttlHours} onChange={(e) => set({ ttlHours: e.target.value })} />
          </Field>
          <Checkbox label="Serve online, from your own PostgreSQL" checked={draft.online} onChange={(e) => set({ online: e.target.checked })} />
          {draft.online && (
            <Field label="Connection" hint={!loading && choices.connections.length === 0 ? "No connection you may use. A workspace admin adds one in Settings." : "Values are kept in its loamz_features schema; nothing else in that database is touched."}>
              <Select aria-label="Connection" value={draft.connection} onValueChange={(connection) => set({ connection })} options={choices.connections} placeholder="Choose a connection" />
            </Field>
          )}
          <DialogFooter className="mt-1">
            <Button type="button" variant="secondary" onClick={() => onOpenChange(false)}>
              Cancel
            </Button>
            <Button type="submit" variant="primary" disabled={busy || loading}>
              {busy ? "Creating…" : "Create"}
            </Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  );
}

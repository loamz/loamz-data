import { useState } from "react";
import * as api from "@/api";
import { Button, DataTable, Input, type Column } from "@/design";
import { previewKeys } from "./definition";

/** The online values of one entity, read through the same route a model uses. */
export function Preview({ ws, view }: { ws: string; view: api.FeatureViewDetail }) {
  const [typed, setTyped] = useState<Record<string, string>>({});
  const [row, setRow] = useState<api.FeatureRow | null>(null);
  const [ms, setMs] = useState(0);
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  const def = view.definition;

  if (!view.online) {
    return <p className="text-sm text-muted">This view is not online, so there are no values to read here. It can still be joined for training.</p>;
  }

  async function read() {
    const keys = previewKeys(def, typed);
    if (!keys.ok) return setError(keys.error);
    setBusy(true);
    setError("");
    const started = performance.now();
    try {
      const answer = await api.onlineFeatures(ws, [view.name], [keys.row]);
      setMs(Math.round(performance.now() - started));
      setRow(answer.rows[0] ?? null);
    } catch (e) {
      setRow(null);
      setError((e as Error).message);
    } finally {
      setBusy(false);
    }
  }

  const rows = row ? def.features.map((f) => ({ name: f.name, value: row[`${view.name}.${f.name}`] ?? null })) : [];
  const columns: Column<(typeof rows)[number]>[] = [
    { key: "name", header: "Feature", cell: (r) => r.name },
    { key: "value", header: "Value", width: "fill", cell: (r) => (r.value === null ? <span className="text-muted">no value</span> : <span className="font-mono">{String(r.value)}</span>) },
  ];
  return (
    <div className="flex max-w-xl flex-col gap-3">
      <form
        noValidate
        className="flex flex-wrap items-center gap-2"
        onSubmit={(e) => {
          e.preventDefault();
          void read();
        }}
      >
        {def.entities.map((entity) => (
          <Input key={entity.key} aria-label={entity.key} className="max-w-48" placeholder={entity.key} value={typed[entity.key] ?? ""} onChange={(e) => setTyped((t) => ({ ...t, [entity.key]: e.target.value }))} autoComplete="off" />
        ))}
        <Button type="submit" variant="secondary" disabled={busy}>
          {busy ? "Reading…" : "Read values"}
        </Button>
      </form>
      {error && <p role="alert" className="text-sm text-danger">{error}</p>}
      {row && (
        <>
          <DataTable columns={columns} rows={rows} rowKey={(r) => r.name} empty="No features." />
          <p className="text-xs text-muted">Answered in {ms} ms. A value is empty when nothing is stored for these keys or it is older than the time to live.</p>
        </>
      )}
    </div>
  );
}

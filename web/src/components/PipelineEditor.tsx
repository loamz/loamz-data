import { Save } from "lucide-react";
import { useEffect, useState } from "react";
import * as api from "@/api";
import { Button, Dialog, DialogContent, DialogFooter, Input, toast } from "@/design";
import { useLoad } from "@/hooks";
import { go } from "@/route";

/** What a new pipeline starts as: two steps, the second after the first. The person edits the steps as JSON; the server checks them. */
export const STARTER: api.PipelineDefinition = {
  description: "",
  schedule: null,
  steps: [
    { id: "load", kind: "sql", sql: "SELECT 1" },
    { id: "report", kind: "sql", sql: "SELECT 2", needs: ["load"], retries: 1 },
  ],
};

const HELP =
  'Steps run in order of "needs". Kinds: sql ({"sql"}), job ({"file": "catalog.schema.volume/path.py", "output": "catalog.schema.volume"}), import ({"file": "catalog.schema.volume/path.csv", "target": "catalog.schema.table", "mode": "create|append|replace"}), ingest_files ({"volume": "catalog.schema.volume", "folder": "incoming", "format": "csv|parquet", "target": "catalog.schema.table"}), maintenance ({"table": "catalog.schema.table", "action": "compact|expire"}). "schedule" is a cron of five fields or null.';

/** A pipeline's definition, as JSON the person can read and change. Saving writes Airflow's file again. */
export function PipelineEditor({ ws, id, canEdit }: { ws: string; id: string; canEdit: boolean }) {
  const loaded = useLoad(() => api.getPipeline(ws, id), `${ws}:${id}`);
  const [text, setText] = useState("");
  const [busy, setBusy] = useState(false);
  useEffect(() => {
    if (loaded.data) setText(JSON.stringify(loaded.data.definition, null, 2));
  }, [loaded.data]);
  if (loaded.error) return <p className="text-sm text-danger">{loaded.error.message}</p>;
  if (!loaded.data) return <p className="text-sm text-muted">Loading…</p>;
  const save = async () => {
    let parsed: api.PipelineDefinition;
    try {
      parsed = JSON.parse(text) as api.PipelineDefinition;
    } catch {
      toast.error("That is not valid JSON");
      return;
    }
    setBusy(true);
    try {
      await api.savePipeline(ws, id, parsed);
      toast.success("Saved", "Airflow picks the change up in a few seconds.");
    } catch (e) {
      toast.error("Could not save", (e as Error).message);
    } finally {
      setBusy(false);
    }
  };
  return (
    <div className="space-y-3">
      <div className="flex items-center gap-2">
        {canEdit && (
          <Button variant="secondary" onClick={() => void save()} disabled={busy}>
            <Save className="size-4" /> Save
          </Button>
        )}
      </div>
      <p className="max-w-3xl text-xs text-muted">{HELP}</p>
      <textarea
        aria-label="Pipeline definition"
        className="h-96 w-full max-w-3xl rounded-md border border-border bg-card p-3 font-mono text-xs"
        value={text}
        readOnly={!canEdit}
        spellCheck={false}
        onChange={(e) => setText(e.target.value)}
      />
    </div>
  );
}

/** Makes a pipeline in a schema from the starter, then opens it. */
export function NewPipeline({ ws, schema, onClose, onMade }: { ws: string; schema: string; onClose: () => void; onMade: (id: string) => void }) {
  const [name, setName] = useState("");
  const [busy, setBusy] = useState(false);
  const make = async () => {
    setBusy(true);
    try {
      const made = await api.createPipeline(ws, schema, name.trim(), STARTER);
      toast.success("Pipeline created");
      onMade(made.id);
    } catch (e) {
      toast.error("Could not create it", (e as Error).message);
    } finally {
      setBusy(false);
    }
  };
  return (
    <Dialog open onOpenChange={(o) => !o && onClose()}>
      <DialogContent title="New pipeline" description="Several steps with dependencies, run by Airflow as you. It starts with two steps to change.">
        <form
          className="mt-4 space-y-4"
          onSubmit={(e) => {
            e.preventDefault();
            void make();
          }}
        >
          <Input autoFocus value={name} onChange={(e) => setName(e.target.value)} placeholder="daily_orders" aria-label="Pipeline name" />
          <DialogFooter>
            <Button type="button" variant="secondary" onClick={onClose}>
              Cancel
            </Button>
            <Button type="submit" variant="primary" disabled={busy || !/^[a-z][a-z0-9_]{0,62}$/.test(name.trim())}>
              Create
            </Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  );
}

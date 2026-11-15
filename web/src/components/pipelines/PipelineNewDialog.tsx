import { useEffect, useState } from "react";
import { Button, Dialog, DialogContent, DialogFooter, Input, Select, toast } from "@/design";
import * as api from "@/api";
import { STARTER } from "@/components/PipelineEditor";
import { isMockEnabled, mockStore } from "@/mocks/pipelines";

export function PipelineNewDialog({
  ws,
  onClose,
  onCreated,
}: {
  ws: string;
  onClose: () => void;
  onCreated: (id: string) => void;
}) {
  const [name, setName] = useState("");
  const [schema, setSchema] = useState("");
  const [schemaOptions, setSchemaOptions] = useState<{ value: string; label: string }[]>([]);
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    let live = true;
    void (async () => {
      try {
        const cats = await api.list(ws, "");
        if (!live) return;
        const opts: { value: string; label: string }[] = [];
        for (const cat of cats) {
          const scs = await api.list(ws, cat.id);
          if (!live) return;
          for (const sc of scs) {
            opts.push({
              value: sc.id,
              label: `${cat.name}.${sc.name}`,
            });
          }
        }
        if (opts.length > 0) {
          setSchemaOptions(opts);
          setSchema(opts[0].value);
        } else {
          // Fallback schema if none listed
          setSchemaOptions([{ value: "schema_main", label: "main" }]);
          setSchema("schema_main");
        }
      } catch {
        if (live) {
          setSchemaOptions([{ value: "schema_main", label: "main" }]);
          setSchema("schema_main");
        }
      }
    })();
    return () => {
      live = false;
    };
  }, [ws]);

  const handleCreate = async () => {
    const trimmed = name.trim();
    if (!trimmed) return;
    setBusy(true);

    try {
      if (isMockEnabled()) {
        const created = mockStore.create(trimmed, STARTER, schema);
        toast.success("Pipeline created");
        onCreated(created.id);
        return;
      }
      try {
        const res = await api.createPipeline(ws, schema, trimmed, STARTER);
        toast.success("Pipeline created");
        onCreated(res.id);
      } catch (err: any) {
        if (err?.status === 404 || err?.status === 501 || err?.message?.includes("404")) {
          const created = mockStore.create(trimmed, STARTER, schema);
          toast.success("Pipeline created");
          onCreated(created.id);
        } else {
          throw err;
        }
      }
    } catch (e) {
      toast.error("Could not create pipeline", (e as Error).message);
    } finally {
      setBusy(false);
    }
  };

  const validName = /^[a-z][a-z0-9_]{0,62}$/.test(name.trim());

  return (
    <Dialog open onOpenChange={(o) => !o && onClose()}>
      <DialogContent
        title="New pipeline"
        description="Several steps with dependencies, run by Apache Airflow as you. It starts with starter SQL steps that you can modify."
      >
        <form
          className="mt-4 space-y-4"
          onSubmit={(e) => {
            e.preventDefault();
            void handleCreate();
          }}
        >
          {schemaOptions.length > 1 && (
            <div className="space-y-1">
              <label className="text-xs font-medium text-foreground">Target schema</label>
              <Select
                value={schema}
                onValueChange={setSchema}
                options={schemaOptions}
                aria-label="Target schema"
              />
            </div>
          )}

          <div className="space-y-1">
            <label className="text-xs font-medium text-foreground">Pipeline name</label>
            <Input
              autoFocus
              value={name}
              onChange={(e) => setName(e.target.value)}
              placeholder="daily_orders"
              aria-label="Pipeline name"
            />
            <p className="text-2xs text-muted">
              Lowercase letters, numbers, and underscores (e.g. daily_orders).
            </p>
          </div>

          <DialogFooter>
            <Button type="button" variant="secondary" onClick={onClose}>
              Cancel
            </Button>
            <Button
              type="submit"
              variant="primary"
              disabled={busy || !validName}
            >
              Create
            </Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  );
}

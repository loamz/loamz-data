import { useEffect, useState } from "react";
import { Button, Dialog, DialogContent, DialogFooter, Input, Select, toast } from "@/design";
import * as api from "@/api";
import { STARTER } from "@/components/PipelineEditor";
import { go } from "@/route";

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
  const [loaded, setLoaded] = useState(false);
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    let live = true;
    void (async () => {
      try {
        const cats = await api.list(ws, "");
        if (!live) return;
        const opts: { value: string; label: string }[] = [];
        for (const cat of cats) {
          if (cat.name === "workspace" || cat.name === "system") continue;
          const scs = await api.list(ws, cat.id);
          if (!live) return;
          for (const sc of scs) {
            if (sc.kind !== "schema") continue;
            opts.push({
              value: sc.id,
              label: `${cat.name}.${sc.name}`,
            });
          }
        }
        if (live) {
          setSchemaOptions(opts);
          setSchema(opts[0]?.value ?? "");
          setLoaded(true);
        }
      } catch {
        if (live) {
          setSchemaOptions([]);
          setSchema("");
          setLoaded(true);
        }
      }
    })();
    return () => {
      live = false;
    };
  }, [ws]);

  const handleCreate = async () => {
    const trimmed = name.trim();
    if (!trimmed || !schema) return;
    setBusy(true);

    try {
      const res = await api.createPipeline(ws, schema, trimmed, STARTER);
      toast.success("Pipeline created");
      onCreated(res.id);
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
        description="Multi-step DAG with dependencies. It starts with editable SQL steps."
      >
        {loaded && schemaOptions.length === 0 ? (
          <div className="mt-4 space-y-4">
            <p className="text-sm text-muted">
              Create a catalog first. The built-in <span className="font-mono text-foreground">workspace</span> and{" "}
              <span className="font-mono text-foreground">system</span> catalogs are managed by Loamz.
            </p>
            <DialogFooter>
              <Button type="button" variant="secondary" onClick={onClose}>
                Cancel
              </Button>
              <Button
                type="button"
                variant="primary"
                onClick={() => {
                  onClose();
                  go({ screen: "catalog", ws, id: null });
                }}
              >
                Open Catalog
              </Button>
            </DialogFooter>
          </div>
        ) : (
        <form
          className="mt-4 space-y-4"
          onSubmit={(e) => {
            e.preventDefault();
            void handleCreate();
          }}
        >
          {schemaOptions.length > 0 && (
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
              disabled={busy || !validName || !schema}
            >
              Create
            </Button>
          </DialogFooter>
        </form>
        )}
      </DialogContent>
    </Dialog>
  );
}

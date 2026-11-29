import { useEffect, useState } from "react";
import { Button, Dialog, DialogContent, DialogFooter, Input, Segmented, Select, toast } from "@/design";
import * as api from "@/api";
import { cronToEnglish } from "@/cron";
import { createScheduledStep, pipelineName } from "@/scheduledStep";

export interface WorkspaceFileTarget {
  volume: string;
  path: string;
  name: string;
}

interface VolumeChoice {
  id: string;
  full: string;
}

const TIMEOUTS = [
  { value: "60", label: "1 minute" },
  { value: "300", label: "5 minutes" },
  { value: "900", label: "15 minutes" },
  { value: "3600", label: "1 hour" },
];

async function listVolumes(ws: string): Promise<VolumeChoice[]> {
  const out: VolumeChoice[] = [];
  for (const c of await api.list(ws, "")) {
    for (const s of await api.list(ws, c.id).catch(() => [])) {
      for (const t of await api.list(ws, s.id).catch(() => [])) {
        if (t.kind === "volume") {
          out.push({ id: t.id, full: `${c.name}.${s.name}.${t.name}` });
        }
      }
    }
  }
  return out;
}

/**
 * Dialog to run or schedule a workspace `.py` or `.sql` file.
 * Supports choosing an output volume or table, timeout, and optional timetable (a one-step pipeline).
 */
export function RunFileJobDialog({
  ws,
  open,
  onOpenChange,
  file,
  initialMode = "run",
  onRunStarted,
  onScheduled,
}: {
  ws: string;
  open: boolean;
  onOpenChange: (o: boolean) => void;
  file: WorkspaceFileTarget | null;
  initialMode?: "run" | "schedule";
  onRunStarted?: (run: api.Run) => void;
  onScheduled?: (pipeline: { id: string; name: string }) => void;
}) {
  const [mode, setMode] = useState<"run" | "schedule">(initialMode);
  const [volumes, setVolumes] = useState<VolumeChoice[] | null>(null);
  const [volumesError, setVolumesError] = useState<string | null>(null);
  const [outputKind, setOutputKind] = useState<"volume" | "table">("volume");
  const [outputVolume, setOutputVolume] = useState("");
  const [outputTable, setOutputTable] = useState("");
  const [timeoutS, setTimeoutS] = useState("300");
  const [scheduleName, setScheduleName] = useState("");
  const [cron, setCron] = useState("0 * * * *");
  const [busy, setBusy] = useState(false);

  const isSql = file ? /\.sql$/i.test(file.name) : false;

  useEffect(() => {
    if (!open) return;
    setMode(initialMode);
    setScheduleName(file ? pipelineName(file.name.replace(/\.[^.]+$/, "")) : "");
    setCron("0 * * * *");
    setOutputTable("");
    setVolumesError(null);
    setVolumes(null);
    listVolumes(ws).then(
      (vols) => {
        setVolumes(vols);
        setOutputVolume((prev) => prev || vols[0]?.id || "");
      },
      (err: unknown) => {
        setVolumes([]);
        setVolumesError(err instanceof Error ? err.message : "Could not load volumes.");
      },
    );
  }, [open, initialMode, file, ws]);

  if (!file) return null;

  /** The file's own volume as `catalog.schema.volume`; a scheduled step names it so, and the pipeline lives in its schema. */
  const fileVolume = volumes?.find((v) => v.id === file.volume)?.full;
  const schedule = async (step: api.PipelineStep) => {
    const name = scheduleName.trim();
    const made = await createScheduledStep(ws, fileVolume!.split(".").slice(0, 2).join("."), name, cron.trim(), step);
    onOpenChange(false);
    onScheduled?.({ id: made.id, name });
  };

  const canSubmit =
    !busy &&
    (mode === "run" || (/^[a-z][a-z0-9_]{0,62}$/.test(scheduleName.trim()) && cron.trim().length > 0 && !!fileVolume)) &&
    (isSql || (outputKind === "volume" ? outputVolume.trim().length > 0 : outputTable.trim().length > 0));

  const handleSubmit = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!canSubmit) return;
    setBusy(true);
    try {
      if (isSql) {
        const blob = await api.download(ws, file.volume, file.path);
        const sql = (await blob.text()).trim();
        if (!sql) {
          throw new Error("The SQL file is empty.");
        }
        if (mode === "run") {
          const r = await api.runStatement(ws, sql, 1000, Math.min(Number(timeoutS), 60));
          onOpenChange(false);
          onRunStarted?.(r);
        } else {
          await schedule({ id: "run", kind: "sql", sql });
        }
      } else {
        const jobSpec = {
          title: file.name,
          file: { volume: file.volume, path: file.path },
          ...(outputKind === "volume" ? { output: outputVolume } : { table_writes: [outputTable.trim()] }),
          timeout_s: Number(timeoutS),
        };
        if (mode === "run") {
          const r = await api.submitJob(ws, jobSpec);
          onOpenChange(false);
          onRunStarted?.(r);
        } else {
          const out = volumes?.find((v) => v.id === outputVolume)?.full;
          await schedule({
            id: "run",
            kind: "job",
            file: `${fileVolume}/${file.path}`,
            ...(outputKind === "volume" ? { output: out } : { table_writes: [outputTable.trim()] }),
            timeout_s: Number(timeoutS),
          });
        }
      }
    } catch (err) {
      toast.error(mode === "run" ? "Could not start job" : "Could not create the pipeline", (err as Error).message);
    } finally {
      setBusy(false);
    }
  };

  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogContent
        title={mode === "run" ? `Run ${file.name}` : `Schedule ${file.name}`}
        description={
          isSql
            ? "Runs this SQL file on the workspace's compute."
            : "Runs this Python file in a sandboxed job with no network access."
        }
        className="max-w-lg"
      >
        <form className="mt-4 space-y-4" onSubmit={handleSubmit}>
          <div className="space-y-1.5">
            <span className="text-xs font-medium text-foreground">When to run</span>
            <div>
              <Segmented
                label="Execution mode"
                value={mode}
                onChange={(v) => setMode(v as "run" | "schedule")}
                options={[
                  { value: "run", label: "Run now" },
                  { value: "schedule", label: "Schedule" },
                ]}
              />
            </div>
          </div>

          {!isSql && (
            <div className="space-y-2">
              <span className="text-xs font-medium text-foreground">Output place</span>
              <div>
                <Segmented
                  label="Output type"
                  value={outputKind}
                  onChange={(v) => setOutputKind(v as "volume" | "table")}
                  options={[
                    { value: "volume", label: "Volume" },
                    { value: "table", label: "Table" },
                  ]}
                />
              </div>
              {outputKind === "volume" ? (
                <div className="space-y-1">
                  <Select
                    aria-label="Output volume"
                    placeholder={volumes === null ? "Loading volumes…" : "Choose a volume"}
                    value={outputVolume}
                    onValueChange={setOutputVolume}
                    options={(volumes ?? []).map((v) => ({ value: v.id, label: v.full }))}
                    disabled={volumes === null || (volumes?.length ?? 0) === 0}
                  />
                  {volumesError && <p className="text-2xs text-danger">{volumesError}</p>}
                  {volumes !== null && volumes.length === 0 && !volumesError && (
                    <p className="text-2xs text-muted">No volumes available in this workspace.</p>
                  )}
                </div>
              ) : (
                <div className="space-y-1">
                  <Input
                    aria-label="Output table"
                    value={outputTable}
                    onChange={(e) => setOutputTable(e.target.value)}
                    placeholder="catalog.schema.table"
                    spellCheck={false}
                  />
                  <span className="block text-2xs text-muted">
                    Full table name the script is permitted to write.
                  </span>
                </div>
              )}
            </div>
          )}

          {!(isSql && mode === "schedule") && (
            <label className="block space-y-1.5">
              <span className="text-xs font-medium text-foreground">Timeout</span>
              <Select aria-label="Timeout" value={timeoutS} onValueChange={setTimeoutS} options={TIMEOUTS} />
            </label>
          )}

          {mode === "schedule" && (
            <div className="space-y-3 rounded-md border border-border bg-card/50 p-3">
              <label className="block space-y-1.5">
                <span className="text-xs font-medium text-foreground">Pipeline name</span>
                <Input
                  aria-label="Pipeline name"
                  value={scheduleName}
                  onChange={(e) => setScheduleName(e.target.value)}
                  placeholder="nightly_job"
                  spellCheck={false}
                />
              </label>
              <label className="block space-y-1.5">
                <span className="text-xs font-medium text-foreground">Cron (UTC)</span>
                <Input
                  aria-label="Cron expression"
                  value={cron}
                  onChange={(e) => setCron(e.target.value)}
                  placeholder="0 * * * *"
                  spellCheck={false}
                />
                <span className="block text-2xs text-muted">{cronToEnglish(cron)}</span>
              </label>
            </div>
          )}

          <DialogFooter>
            <Button type="button" variant="secondary" onClick={() => onOpenChange(false)} disabled={busy}>
              Cancel
            </Button>
            <Button type="submit" variant="primary" disabled={!canSubmit}>
              {busy ? "Submitting…" : mode === "run" ? "Run" : "Create pipeline"}
            </Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  );
}

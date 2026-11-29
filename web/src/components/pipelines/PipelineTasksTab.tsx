import { useEffect, useMemo, useState } from "react";
import {
  ArrowRight,
  CheckCircle2,
  Code2,
  Database,
  FileCode,
  GitBranch,
  Plus,
  Save,
  TerminalSquare,
  Trash2,
  Upload,
} from "lucide-react";
import { Checkbox, Badge, Button, Input, Select, Textarea, toast } from "@/design";
import type { PipelineDefinition, PipelineRun, PipelineStep } from "@/api";
import * as api from "@/api";
import { computeStepDepths } from "./PipelineGraph";
import { PipelineStatusBadge } from "./PipelineBits";

const STEP_KINDS: { kind: PipelineStep["kind"]; label: string; desc: string }[] = [
  { kind: "sql", label: "SQL", desc: "Run a SQL statement" },
  { kind: "check", label: "Check", desc: "Assert a data quality rule" },
  { kind: "job", label: "File", desc: "Run a Python or SQL file" },
  { kind: "import", label: "Import", desc: "Load a file into a table" },
  { kind: "ingest", label: "Ingest", desc: "Ingest from a source" },
  { kind: "ingest_files", label: "New files", desc: "Load the new files of a folder" },
  { kind: "maintenance", label: "Maintain", desc: "Compact a table or expire old versions" },
];

function stepIcon(kind: PipelineStep["kind"]) {
  switch (kind) {
    case "sql":
      return <TerminalSquare className="size-4 text-muted" />;
    case "check":
      return <CheckCircle2 className="size-4 text-muted" />;
    case "job":
      return <FileCode className="size-4 text-muted" />;
    case "import":
    case "ingest":
    case "ingest_files":
      return <Upload className="size-4 text-muted" />;
    default:
      return <Database className="size-4 text-muted" />;
  }
}

function cleanDefinition(def: PipelineDefinition): PipelineDefinition {
  const steps = def.steps.map(
    (s) =>
      Object.fromEntries(
        Object.entries(s).filter(
          ([key, value]) =>
            !(value === "" || value === null || value === undefined || (Array.isArray(value) && value.length === 0) || (key === "retries" && value === 0)),
        ),
      ) as unknown as api.PipelineStep,
  );
  return {
    ...(def.description ? { description: def.description } : {}),
    schedule: def.schedule ?? null,
    ...(def.max_active_runs && def.max_active_runs !== 1 ? { max_active_runs: def.max_active_runs } : {}),
    ...(def.params?.length ? { params: def.params } : {}),
    ...(def.notify ? { notify: def.notify } : {}),
    ...(def.webhook_ref ? { webhook_ref: def.webhook_ref } : {}),
    ...(def.tags?.length ? { tags: def.tags } : {}),
    steps,
  };
}

/** A new step of one kind, with that kind's own fields only. */
function emptyStep(kind: PipelineStep["kind"]): Omit<PipelineStep, "id"> {
  switch (kind) {
    case "sql":
    case "check":
      return { kind, sql: "SELECT 1" };
    case "job":
      return { kind, file: "", output: "" };
    case "import":
      return { kind, file: "", target: "", mode: "append" };
    case "ingest_files":
      return { kind, volume: "", folder: "", format: "csv", target: "" };
    case "maintenance":
      return { kind, table: "", action: "compact" };
    default:
      return { kind };
  }
}

/** Does `from` already wait, directly or through others, for `on`? */
function dependsOn(steps: PipelineStep[], from: string, on: string, seen = new Set<string>()): boolean {
  if (seen.has(from)) return false;
  seen.add(from);
  const needs = steps.find((s) => s.id === from)?.needs ?? [];
  return needs.includes(on) || needs.some((n) => dependsOn(steps, n, on, seen));
}

export function PipelineTasksTab({
  ws,
  pipelineId,
  definition,
  latestRun,
  canEdit,
  onSaved,
}: {
  ws: string;
  pipelineId: string;
  definition: PipelineDefinition;
  latestRun: PipelineRun | null;
  canEdit: boolean;
  onSaved: () => void;
}) {
  const [mode, setMode] = useState<"visual" | "json">("visual");
  const [draft, setDraft] = useState<PipelineDefinition>(() => cleanDefinition(definition));
  const [selectedId, setSelectedId] = useState<string | null>(() => definition.steps[0]?.id ?? null);
  const [jsonText, setJsonText] = useState(() => JSON.stringify(cleanDefinition(definition), null, 2));
  const [dirty, setDirty] = useState(false);
  const [saving, setSaving] = useState(false);

  useEffect(() => {
    const cleaned = cleanDefinition(definition);
    setDraft(cleaned);
    setJsonText(JSON.stringify(cleaned, null, 2));
    setDirty(false);
    setSelectedId((prev) =>
      prev && cleaned.steps.some((s) => s.id === prev) ? prev : cleaned.steps[0]?.id ?? null,
    );
  }, [definition]);

  const depths = useMemo(() => computeStepDepths(draft.steps), [draft.steps]);
  const layers = useMemo(() => {
    const map = new Map<number, PipelineStep[]>();
    for (const s of draft.steps) {
      const d = depths.get(s.id) ?? 0;
      const arr = map.get(d) ?? [];
      arr.push(s);
      map.set(d, arr);
    }
    return [...map.entries()].sort((a, b) => a[0] - b[0]);
  }, [draft.steps, depths]);

  const stepRunMap = useMemo(() => {
    const m = new Map<string, PipelineRun["steps"][number]>();
    for (const sr of latestRun?.steps ?? []) m.set(sr.id, sr);
    return m;
  }, [latestRun]);

  const selectedStep = draft.steps.find((s) => s.id === selectedId) ?? null;

  const updateStep = (stepId: string, patch: Partial<PipelineStep>) => {
    setDraft((prev) => {
      const next = {
        ...prev,
        steps: prev.steps.map((s) => (s.id === stepId ? { ...s, ...patch } : s)),
      };
      setJsonText(JSON.stringify(cleanDefinition(next), null, 2));
      return next;
    });
    setDirty(true);
  };

  const changeKind = (stepId: string, kind: PipelineStep["kind"]) => {
    setDraft((prev) => {
      const next = {
        ...prev,
        steps: prev.steps.map((s) => (s.id === stepId ? { id: s.id, needs: s.needs, retries: s.retries, ...emptyStep(kind) } : s)),
      };
      setJsonText(JSON.stringify(cleanDefinition(next), null, 2));
      return next;
    });
    setDirty(true);
  };

  const addStep = (kind: PipelineStep["kind"]) => {
    let idx = draft.steps.length + 1;
    let newId = `${kind}_${idx}`;
    while (draft.steps.some((s) => s.id === newId)) {
      idx += 1;
      newId = `${kind}_${idx}`;
    }
    const newStep: PipelineStep = { id: newId, ...(selectedStep ? { needs: [selectedStep.id] } : {}), ...emptyStep(kind) };
    setDraft((prev) => {
      const next = { ...prev, steps: [...prev.steps, newStep] };
      setJsonText(JSON.stringify(cleanDefinition(next), null, 2));
      return next;
    });
    setSelectedId(newId);
    setDirty(true);
  };

  const removeStep = (stepId: string) => {
    setDraft((prev) => {
      const nextSteps = prev.steps
        .filter((s) => s.id !== stepId)
        .map((s) => (s.needs ? { ...s, needs: s.needs.filter((n) => n !== stepId) } : s));
      const next = { ...prev, steps: nextSteps };
      setJsonText(JSON.stringify(cleanDefinition(next), null, 2));
      return next;
    });
    if (selectedId === stepId) setSelectedId(null);
    setDirty(true);
  };

  const handleSave = async () => {
    let payload: PipelineDefinition;
    if (mode === "json") {
      try {
        payload = JSON.parse(jsonText) as PipelineDefinition;
      } catch {
        toast.error("Invalid JSON", "Fix JSON syntax before saving.");
        return;
      }
    } else {
      payload = cleanDefinition(draft);
    }
    setSaving(true);
    try {
      await api.savePipeline(ws, pipelineId, payload);
      toast.success("Tasks saved");
      setDirty(false);
      onSaved();
    } catch (e) {
      toast.error("Could not save tasks", (e as Error).message);
    } finally {
      setSaving(false);
    }
  };

  /** One text setting of the selected step. */
  const field = (label: string, key: "file" | "output" | "volume" | "folder" | "target" | "table", placeholder: string) =>
    selectedStep && (
      <div className="space-y-1">
        <label className="text-xs font-medium text-foreground">{label}</label>
        <Input
          aria-label={label}
          readOnly={!canEdit}
          value={selectedStep[key] ?? ""}
          onChange={(e) => updateStep(selectedStep.id, { [key]: e.target.value })}
          placeholder={placeholder}
          className="font-mono text-xs"
        />
      </div>
    );

  return (
    <div className="space-y-4">
      {/* Toolbar: Add-task palette + Visual/JSON toggle + Save */}
      <div className="flex flex-wrap items-center justify-between gap-3 border-b border-border pb-3">
        <div className="flex flex-wrap items-center gap-1.5">
          {canEdit && mode === "visual" && (
            <>
              <span className="mr-1 text-xs text-muted">Add task:</span>
              {STEP_KINDS.map((k) => (
                <Button
                  key={k.kind}
                  variant="secondary"
                  size="sm"
                  title={k.desc}
                  onClick={() => addStep(k.kind)}
                >
                  <Plus className="size-3.5" /> {k.label}
                </Button>
              ))}
            </>
          )}
        </div>

        <div className="flex items-center gap-2">
          <div className="inline-flex items-center rounded-lg border border-border bg-background p-0.5 text-xs">
            <button
              type="button"
              onClick={() => setMode("visual")}
              className={`inline-flex cursor-pointer items-center gap-1.5 rounded-md px-2.5 py-1 font-medium transition-colors ${
                mode === "visual" ? "bg-card text-foreground shadow-sm" : "text-muted hover:text-foreground"
              }`}
            >
              <GitBranch className="size-3.5" /> Visual
            </button>
            <button
              type="button"
              onClick={() => {
                setJsonText(JSON.stringify(cleanDefinition(draft), null, 2));
                setMode("json");
              }}
              className={`inline-flex cursor-pointer items-center gap-1.5 rounded-md px-2.5 py-1 font-medium transition-colors ${
                mode === "json" ? "bg-card text-foreground shadow-sm" : "text-muted hover:text-foreground"
              }`}
            >
              <Code2 className="size-3.5" /> As code
            </button>
          </div>

          {canEdit && (
            <Button
              variant="primary"
              size="sm"
              disabled={saving || !dirty}
              onClick={() => void handleSave()}
            >
              <Save className="size-4" /> {saving ? "Saving…" : dirty ? "Save changes" : "Saved"}
            </Button>
          )}
        </div>
      </div>

      {mode === "json" ? (
        <div className="space-y-2">
          <p className="text-xs text-muted">
            Steps run in order of <code className="font-mono">needs</code>. Supported kinds:{" "}
            <code className="font-mono">sql</code>, <code className="font-mono">check</code>,{" "}
            <code className="font-mono">job</code>, <code className="font-mono">import</code>,{" "}
            <code className="font-mono">ingest</code>, <code className="font-mono">ingest_files</code>,{" "}
            <code className="font-mono">maintenance</code>.
          </p>
          <Textarea
            aria-label="Pipeline JSON definition"
            rows={18}
            value={jsonText}
            readOnly={!canEdit}
            spellCheck={false}
            onChange={(e) => {
              setJsonText(e.target.value);
              setDirty(true);
            }}
            className="font-mono text-xs"
          />
        </div>
      ) : (
        <div className="grid gap-4 lg:grid-cols-[minmax(0,1fr)_20rem]">
          {/* DAG Canvas */}
          <div className="overflow-x-auto rounded-xl border border-border bg-card/50 p-5">
            {draft.steps.length === 0 ? (
              <div className="py-16 text-center text-xs text-muted">
                No tasks yet. Use the Add task buttons above to add your first step.
              </div>
            ) : (
              <div className="flex min-w-max items-start gap-6">
                {layers.map(([depth, layerSteps], idx) => (
                  <div key={depth} className="flex items-start gap-6">
                    {idx > 0 && (
                      <div className="flex self-center text-muted">
                        <ArrowRight className="size-4" />
                      </div>
                    )}
                    <div className="flex flex-col gap-3">
                      {layerSteps.map((step) => {
                        const sr = stepRunMap.get(step.id);
                        const isSelected = selectedId === step.id;
                        return (
                          <button
                            key={step.id}
                            type="button"
                            onClick={() => setSelectedId(step.id)}
                            className={`flex w-52 cursor-pointer flex-col gap-2 rounded-xl border bg-card p-3 text-left transition-all ${
                              isSelected
                                ? "border-foreground ring-1 ring-foreground"
                                : "border-border hover:border-border-hover"
                            }`}
                          >
                            <div className="flex items-center justify-between gap-2">
                              <span className="inline-flex min-w-0 items-center gap-1.5">
                                {stepIcon(step.kind)}
                                <span className="truncate font-mono text-xs font-semibold text-foreground">
                                  {step.id}
                                </span>
                              </span>
                              <Badge tone="neutral">{step.kind}</Badge>
                            </div>
                            {step.needs && step.needs.length > 0 && (
                              <p className="truncate text-2xs text-muted">
                                after {step.needs.join(", ")}
                              </p>
                            )}
                            {sr && (
                              <div className="pt-0.5">
                                <PipelineStatusBadge state={sr.state} />
                              </div>
                            )}
                          </button>
                        );
                      })}
                    </div>
                  </div>
                ))}
              </div>
            )}
          </div>

          {/* Step Editor Side Panel */}
          <div className="rounded-xl border border-border bg-card p-4">
            {!selectedStep ? (
              <p className="py-8 text-center text-xs text-muted">
                Click any task on the graph to view or edit its settings.
              </p>
            ) : (
              <div className="space-y-3">
                <div className="flex items-center justify-between border-b border-border pb-2">
                  <span className="font-mono text-sm font-semibold text-foreground">{selectedStep.id}</span>
                  {canEdit && draft.steps.length > 1 && (
                    <Button
                      variant="ghost"
                      size="icon-sm"
                      aria-label={`Delete ${selectedStep.id}`}
                      onClick={() => removeStep(selectedStep.id)}
                      className="text-danger hover:text-danger"
                    >
                      <Trash2 className="size-4" />
                    </Button>
                  )}
                </div>

                <div className="space-y-1">
                  <label className="text-xs font-medium text-foreground">Kind</label>
                  <Select
                    aria-label="Step kind"
                    value={selectedStep.kind}
                    disabled={!canEdit}
                    onValueChange={(v) => changeKind(selectedStep.id, v as PipelineStep["kind"])}
                    options={STEP_KINDS.map((k) => ({ value: k.kind, label: k.label }))}
                  />
                </div>

                {(selectedStep.kind === "sql" || selectedStep.kind === "check") && (
                  <div className="space-y-1">
                    <label className="text-xs font-medium text-foreground">SQL</label>
                    <Textarea
                      aria-label="Step SQL"
                      rows={6}
                      readOnly={!canEdit}
                      value={selectedStep.sql ?? ""}
                      onChange={(e) => updateStep(selectedStep.id, { sql: e.target.value })}
                      className="font-mono text-xs"
                    />
                  </div>
                )}

                {selectedStep.kind === "job" && (
                  <>
                    {field("Python file", "file", "catalog.schema.volume/script.py")}
                    {field("Output volume", "output", "catalog.schema.volume")}
                  </>
                )}

                {selectedStep.kind === "ingest_files" && (
                  <>
                    {field("Volume", "volume", "catalog.schema.volume")}
                    {field("Folder", "folder", "incoming")}
                    <Select
                      aria-label="File format"
                      value={selectedStep.format ?? "csv"}
                      disabled={!canEdit}
                      onValueChange={(v) => updateStep(selectedStep.id, { format: v as "csv" | "parquet" })}
                      options={[
                        { value: "csv", label: "CSV" },
                        { value: "parquet", label: "Parquet" },
                      ]}
                    />
                    {field("Target table", "target", "catalog.schema.table")}
                  </>
                )}

                {selectedStep.kind === "maintenance" && (
                  <>
                    {field("Table", "table", "catalog.schema.table")}
                    <Select
                      aria-label="Maintenance action"
                      value={selectedStep.action ?? "compact"}
                      disabled={!canEdit}
                      onValueChange={(v) => updateStep(selectedStep.id, { action: v as "compact" | "expire", older_than: undefined })}
                      options={[
                        { value: "compact", label: "Compact small files" },
                        { value: "expire", label: "Expire old versions" },
                      ]}
                    />
                  </>
                )}

                {(selectedStep.kind === "import" || selectedStep.kind === "ingest") && (
                  <>
                    <div className="space-y-1">
                      <label className="text-xs font-medium text-foreground">Source file</label>
                      <Input
                        aria-label="Source file"
                        readOnly={!canEdit}
                        value={selectedStep.file ?? ""}
                        onChange={(e) => updateStep(selectedStep.id, { file: e.target.value })}
                        className="font-mono text-xs"
                      />
                    </div>
                    <div className="space-y-1">
                      <label className="text-xs font-medium text-foreground">Target table</label>
                      <Input
                        aria-label="Target table"
                        readOnly={!canEdit}
                        value={selectedStep.target ?? ""}
                        onChange={(e) => updateStep(selectedStep.id, { target: e.target.value })}
                        className="font-mono text-xs"
                      />
                    </div>
                  </>
                )}

                <fieldset className="space-y-1.5">
                  <legend className="text-xs font-medium text-foreground">Runs after</legend>
                  {draft.steps.length < 2 ? (
                    <p className="text-xs text-muted">It is the only task.</p>
                  ) : (
                    draft.steps
                      .filter((other) => other.id !== selectedStep.id)
                      .map((other) => {
                        const needs = selectedStep.needs ?? [];
                        const on = needs.includes(other.id);
                        return (
                          <Checkbox
                            key={other.id}
                            label={other.id}
                            checked={on}
                            // A task cannot wait for one that already waits for it.
                            disabled={!canEdit || (!on && dependsOn(draft.steps, other.id, selectedStep.id))}
                            onChange={(e) => updateStep(selectedStep.id, { needs: e.target.checked ? [...needs, other.id] : needs.filter((n) => n !== other.id) })}
                          />
                        );
                      })
                  )}
                </fieldset>

                <div className="space-y-1">
                  <label className="text-xs font-medium text-foreground">Retries</label>
                  <Input
                    aria-label="Step retries"
                    type="number"
                    min={0}
                    max={5}
                    readOnly={!canEdit}
                    value={String(selectedStep.retries ?? 0)}
                    onChange={(e) => updateStep(selectedStep.id, { retries: Number(e.target.value) || 0 })}
                    className="text-xs"
                  />
                </div>
              </div>
            )}
          </div>
        </div>
      )}
    </div>
  );
}

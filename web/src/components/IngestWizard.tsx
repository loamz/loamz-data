import { useEffect, useState } from "react";
import {
  Calendar,
  CheckCircle2,
  ChevronRight,
  Folder,
  Globe,
  Loader2,
  Play,
  Table2,
  XCircle,
} from "lucide-react";
import * as api from "@/api";
import { StateBadge } from "@/components/RunBits";
import {
  Button,
  Dialog,
  DialogContent,
  DialogFooter,
  Input,
  Segmented,
  Select,
  toast,
} from "@/design";
import { go } from "@/route";
import { cronToEnglish } from "@/cron";
import { DatabaseIngest } from "./ingest/DatabaseIngest";
import {
  deriveDefaultTableName,
  inferFormat,
  parseTargetTable,
  validateIngestRequest,
  type IngestConfig,
  type IngestExecutionOption,
  type IngestMode,
  type IngestSourceType,
} from "@/ingestUtils";

export interface IngestWizardProps {
  ws: string;
  open: boolean;
  onOpenChange: (open: boolean) => void;
  initialSourceType?: IngestSourceType;
  initialVolumeId?: string;
  initialPath?: string;
  initialTarget?: string;
  initialMode?: IngestMode;
  onSuccess?: (result: {
    type: "run" | "schedule";
    id: string;
    run?: api.Run;
    schedule?: api.Schedule;
  }) => void;
}

export function IngestWizard({
  ws,
  open,
  onOpenChange,
  initialSourceType = "volume",
  initialVolumeId = "",
  initialPath = "",
  initialTarget = "",
  initialMode = "create",
  onSuccess,
}: IngestWizardProps) {
  // Source configuration
  const [sourceType, setSourceType] = useState<IngestSourceType>(initialSourceType);
  const [volumes, setVolumes] = useState<api.SearchHit[]>([]);
  const [volumesLoading, setVolumesLoading] = useState(false);
  const [chosenVolumeId, setChosenVolumeId] = useState(initialVolumeId);
  const [volumePath, setVolumePath] = useState(initialPath);
  const [url, setUrl] = useState("");

  // Target and mode
  const [targetTable, setTargetTable] = useState(initialTarget);
  const [mode, setMode] = useState<IngestMode>(initialMode);

  // Execution options
  const [executionOption, setExecutionOption] = useState<IngestExecutionOption>("run_now");
  const [scheduleName, setScheduleName] = useState("");
  const [cadenceType, setCadenceType] = useState<"hourly" | "daily" | "custom">("hourly");
  const [customCron, setCustomCron] = useState("0 * * * *");
  const [maxFiles, setMaxFiles] = useState(1);

  // Progress and results
  const [submitting, setSubmitting] = useState(false);
  const [run, setRun] = useState<api.Run | null>(null);
  const [createdSchedule, setCreatedSchedule] = useState<api.Schedule | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [rowCount, setRowCount] = useState<number | null>(null);
  const [targetTableId, setTargetTableId] = useState<string | null>(null);

  // Reset and initialize state whenever modal opens
  useEffect(() => {
    if (!open) {
      setRun(null);
      setCreatedSchedule(null);
      setError(null);
      setRowCount(null);
      setTargetTableId(null);
      setSubmitting(false);
      return;
    }

    setSourceType(initialSourceType);
    setChosenVolumeId(initialVolumeId);
    setVolumePath(initialPath);
    setUrl("");
    setTargetTable(initialTarget);
    setMode(initialMode);
    setExecutionOption("run_now");
    setScheduleName("");
    setCadenceType("hourly");
    setCustomCron("0 * * * *");
    setMaxFiles(1);
    setRun(null);
    setCreatedSchedule(null);
    setError(null);
    setRowCount(null);
    setTargetTableId(null);
    setSubmitting(false);

    // Load available volumes
    setVolumesLoading(true);
    api
      .search(ws, { kind: "volume" })
      .then((items) => {
        setVolumes(items);
        if (!initialVolumeId && items.length > 0) {
          setChosenVolumeId(items[0]!.id);
        }
      })
      .catch(() => {
        setVolumes([]);
      })
      .finally(() => {
        setVolumesLoading(false);
      });
  }, [open, ws, initialSourceType, initialVolumeId, initialPath, initialTarget, initialMode]);

  // Derive cadence expression
  const effectiveCadence =
    cadenceType === "hourly"
      ? "0 * * * *"
      : cadenceType === "daily"
        ? "0 0 * * *"
        : customCron.trim();

  // Active configuration for validation
  const currentConfig: IngestConfig = {
    sourceType,
    volume: sourceType === "volume" ? chosenVolumeId : undefined,
    path: sourceType === "volume" ? volumePath : undefined,
    folder: sourceType === "volume" ? volumePath : undefined,
    url: sourceType === "url" ? url : undefined,
    target: targetTable,
    mode,
    executionOption,
    scheduleName:
      executionOption === "schedule"
        ? scheduleName.trim() || `Ingest into ${targetTable.trim() || "table"}`
        : undefined,
    cadence: executionOption === "schedule" ? effectiveCadence : undefined,
    maxFiles: executionOption === "schedule" ? maxFiles : undefined,
  };

  const validation = validateIngestRequest(currentConfig);

  // Target table validation feedback
  const targetParsed = parseTargetTable(targetTable);
  const targetInvalid = Boolean(targetTable.trim() && !targetParsed);

  // Execution states
  const isExecuting = submitting || (run !== null && api.isRunning(run));
  const hasFinishedRun = run !== null && !api.isRunning(run);
  const isRunSuccess = hasFinishedRun && run.state === "succeeded";
  const hasFinishedSchedule = createdSchedule !== null;
  const isSuccess = isRunSuccess || hasFinishedSchedule;

  // Derive default table name when path or url changes if target is empty
  const handlePathChange = (val: string) => {
    setVolumePath(val);
    if (!targetTable) {
      const derived = deriveDefaultTableName(val);
      if (derived) {
        setTargetTable(`main.default.${derived}`);
      }
    }
  };

  const handleUrlChange = (val: string) => {
    setUrl(val);
    if (!targetTable) {
      const derived = deriveDefaultTableName(val);
      if (derived) {
        setTargetTable(`main.default.${derived}`);
      }
    }
  };

  const handleSubmit = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!validation.valid || isExecuting) return;

    setError(null);
    setRowCount(null);
    setTargetTableId(null);
    setSubmitting(true);

    if (executionOption === "run_now") {
      try {
        const payload: api.ImportFileRequest =
          sourceType === "volume"
            ? {
                target: targetTable.trim(),
                volume: chosenVolumeId,
                path: volumePath.trim(),
                mode,
                format: inferFormat(volumePath),
              }
            : {
                target: targetTable.trim(),
                url: url.trim(),
                mode,
                format: inferFormat(url),
              };

        let r = await api.importFile(ws, payload);
        setRun(r);
        setSubmitting(false);

        // Poll until finished
        while (api.isRunning(r)) {
          await new Promise((resolve) => setTimeout(resolve, 400));
          r = await api.run(ws, r.id);
          setRun(r);
        }

        if (r.state === "succeeded") {
          // Attempt parsing row count from stdout
          try {
            const out = JSON.parse(r.stdout || "{}");
            if (typeof out.rows === "number") {
              setRowCount(out.rows);
            }
          } catch {
            // standard text output
          }

          // Resolve target table id for quick link
          if (targetParsed) {
            try {
              const cats = await api.list(ws, "");
              const cat = cats.find((c) => c.name === targetParsed.catalog);
              if (cat) {
                const scs = await api.list(ws, cat.id);
                const sc = scs.find((s) => s.name === targetParsed.schema);
                if (sc) {
                  const items = await api.list(ws, sc.id);
                  const tbl = items.find(
                    (t) => t.name === targetParsed.table && t.kind === "table",
                  );
                  if (tbl) setTargetTableId(tbl.id);
                }
              }
            } catch {
              // optional navigation aid
            }
          }

          onSuccess?.({ type: "run", id: r.id, run: r });
          toast.success("Import completed successfully");
        } else {
          setError(r.error || r.stderr || `Import ${r.state.replace("_", " ")}.`);
        }
      } catch (err) {
        setSubmitting(false);
        setError((err as Error).message);
      }
    } else {
      // Option B: Keep ingesting (schedule)
      try {
        const name =
          scheduleName.trim() || `Ingest into ${targetTable.trim() || "table"}`;
        const folder = volumePath.trim();
        const format = inferFormat(folder);
        const schedPayload = {
          name,
          cadence: effectiveCadence,
          cron: effectiveCadence,
          ingest: {
            volume: chosenVolumeId,
            folder,
            format,
            target: targetTable.trim(),
            max_files: maxFiles,
          },
        };

        const s = await api.createSchedule(ws, schedPayload as any);
        setCreatedSchedule(s);
        setSubmitting(false);
        onSuccess?.({ type: "schedule", id: s.id, schedule: s });
        toast.success("Ingest schedule created");
      } catch (err) {
        setSubmitting(false);
        setError((err as Error).message);
      }
    }
  };

  const volumeOptions = volumes.map((v) => ({
    value: v.id,
    label: v.path || v.name,
  }));

  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogContent
        title="Ingest data"
        description="Load data into Iceberg tables from a volume or web address, immediately or on a recurring schedule."
        className="max-w-xl"
      >
        {/* Execution progress view */}
        {isExecuting && (
          <div className="mt-4 space-y-4 rounded-xl border border-border bg-background/50 p-4">
            <div className="flex items-center gap-3">
              <Loader2 className="size-5 animate-spin text-accent" />
              <div className="min-w-0 flex-1">
                <div className="flex items-center gap-2">
                  <span className="text-sm font-medium text-foreground">
                    {sourceType === "url" ? "Importing from web address" : `Importing ${volumePath}`}
                  </span>
                  {run && <StateBadge state={run.state} />}
                </div>
                <p className="truncate text-xs text-muted">
                  Target: {targetTable} · Mode: {mode === "create" ? "new table" : mode === "append" ? "append" : "replace table"}
                </p>
              </div>
            </div>
          </div>
        )}

        {/* Success confirmation view */}
        {isSuccess && (
          <div className="mt-4 space-y-4 rounded-xl border border-border bg-background/50 p-4">
            <div className="flex items-start gap-3">
              <CheckCircle2 className="mt-0.5 size-5 shrink-0 text-success" />
              <div className="space-y-1">
                <h4 className="text-sm font-medium text-foreground">
                  {hasFinishedSchedule ? "Ingest schedule created" : "Import complete"}
                </h4>
                <p className="text-xs text-muted">
                  {hasFinishedSchedule
                    ? `Schedule "${createdSchedule?.name}" is active. Trigger: ${cronToEnglish(effectiveCadence)}. New files in folder will be ingested automatically.`
                    : rowCount !== null
                      ? `Imported ${rowCount.toLocaleString()} ${rowCount === 1 ? "row" : "rows"} into ${targetTable}.`
                      : `Data imported successfully into ${targetTable}.`}
                </p>
              </div>
            </div>

            <div className="flex items-center gap-2 pt-2">
              {targetTableId && (
                <Button
                  variant="primary"
                  onClick={() => {
                    onOpenChange(false);
                    go({ screen: "catalog", ws, id: targetTableId });
                  }}
                >
                  <Table2 className="size-4" /> Open table <ChevronRight className="size-3.5" />
                </Button>
              )}
              {hasFinishedSchedule && (
                <Button
                  variant="primary"
                  onClick={() => {
                    onOpenChange(false);
                    go({ screen: "jobs", ws });
                  }}
                >
                  <Calendar className="size-4" /> View in Jobs <ChevronRight className="size-3.5" />
                </Button>
              )}
              <Button variant="secondary" onClick={() => onOpenChange(false)}>
                Done
              </Button>
            </div>
          </div>
        )}

        {/* Error message view */}
        {error && (
          <div className="mt-4 flex items-start gap-3 rounded-xl border border-danger/30 bg-danger/10 p-3 text-xs text-danger">
            <XCircle className="mt-0.5 size-4 shrink-0 text-danger" />
            <div className="flex-1 space-y-1">
              <span className="font-medium">Ingest error:</span>
              <p className="break-words font-mono text-2xs leading-relaxed">{error}</p>
            </div>
          </div>
        )}

        {/* Main form view (hidden during active execution or after success) */}
        {!isExecuting && !isSuccess && (
          <div className="mt-4 space-y-4">
            {/* 1. Source selection */}
            <div className="space-y-2">
              <span className="text-xs font-medium text-foreground">Source</span>
              <div>
                <Segmented
                  label="Source selection"
                  value={sourceType}
                  onChange={(v) => {
                    setSourceType(v);
                    if (v !== "volume" && executionOption === "schedule") {
                      setExecutionOption("run_now");
                    }
                  }}
                  options={[
                    { value: "volume", label: "Volume folder/file" },
                    { value: "url", label: "URL (https)" },
                    { value: "connection", label: "From a database or app" },
                  ]}
                />
              </div>
            </div>

            {sourceType === "connection" ? (
              <DatabaseIngest
                ws={ws}
                onSuccess={(r) => {
                  if (onSuccess) onSuccess({ type: "run", id: r.id, run: r });
                  onOpenChange(false);
                }}
                onCancel={() => onOpenChange(false)}
              />
            ) : (
              <form className="space-y-4" onSubmit={handleSubmit}>
                <div className="space-y-2">
                  {sourceType === "volume" ? (
                    <div className="grid gap-3 sm:grid-cols-2 pt-1">
                      <label className="block space-y-1.5">
                        <span className="text-xs font-medium text-foreground">Volume</span>
                        <Select
                          value={chosenVolumeId}
                          onValueChange={setChosenVolumeId}
                          placeholder={volumesLoading ? "Loading volumes…" : "Select a volume"}
                          options={volumeOptions}
                          disabled={volumesLoading || volumeOptions.length === 0}
                        />
                      </label>
                      <label className="block space-y-1.5">
                        <span className="text-xs font-medium text-foreground">
                          {executionOption === "schedule" ? "Folder in volume" : "Folder or file path"}
                        </span>
                        <Input
                          value={volumePath}
                          onChange={(e) => handlePathChange(e.target.value)}
                          placeholder={executionOption === "schedule" ? "raw/incoming" : "data/orders.parquet"}
                          spellCheck={false}
                        />
                      </label>
                    </div>
                  ) : (
                    <div className="pt-1">
                      <label className="block space-y-1.5">
                        <span className="text-xs font-medium text-foreground">Web address (HTTPS)</span>
                        <Input
                          value={url}
                          onChange={(e) => handleUrlChange(e.target.value)}
                          placeholder="https://example.com/data.parquet"
                          spellCheck={false}
                        />
                      </label>
                    </div>
                  )}
                </div>

            {/* 2. Target table */}
            <label className="block space-y-1.5">
              <span className="text-xs font-medium text-foreground">Target table</span>
              <Input
                value={targetTable}
                onChange={(e) => setTargetTable(e.target.value)}
                placeholder="catalog.schema.table"
                spellCheck={false}
                aria-invalid={targetInvalid}
              />
              <span
                className={`block text-2xs ${targetInvalid ? "text-danger" : "text-muted"}`}
              >
                {targetInvalid
                  ? "Target must be in catalog.schema.table format (letters, numbers, and underscores)."
                  : "Full catalog.schema.table destination for the ingested data."}
              </span>
            </label>

            {/* 3. Mode selection */}
            <div className="space-y-1.5">
              <span className="text-xs font-medium text-foreground">Mode</span>
              <div>
                <Segmented
                  label="Ingest mode"
                  value={mode}
                  onChange={setMode}
                  options={[
                    { value: "create", label: "New table" },
                    { value: "append", label: "Append to existing" },
                    { value: "replace", label: "Replace table" },
                  ]}
                />
              </div>
            </div>

            {/* 4. Execution options */}
            <div className="space-y-2 pt-1 border-t border-border">
              <span className="text-xs font-medium text-foreground">Execution</span>
              <div>
                <Segmented
                  label="Execution option"
                  value={executionOption}
                  onChange={(v) => {
                    if (v === "schedule" && sourceType === "url") {
                      setSourceType("volume");
                    }
                    setExecutionOption(v);
                  }}
                  options={[
                    { value: "run_now", label: "Run now" },
                    { value: "schedule", label: "Keep ingesting" },
                  ]}
                />
              </div>

              {/* Schedule options when Option B is selected */}
              {executionOption === "schedule" && (
                <div className="mt-3 space-y-3 rounded-lg border border-border bg-background/50 p-3">
                  <label className="block space-y-1.5">
                    <span className="text-xs font-medium text-foreground">
                      Schedule name <span className="font-normal text-muted">(optional)</span>
                    </span>
                    <Input
                      value={scheduleName}
                      onChange={(e) => setScheduleName(e.target.value)}
                      placeholder={`Ingest into ${targetTable || "table"}`}
                    />
                  </label>

                  <div className="grid gap-3 sm:grid-cols-2">
                    <div className="space-y-1.5">
                      <span className="text-xs font-medium text-foreground">Cadence</span>
                      <Select
                        value={cadenceType}
                        onValueChange={(v) =>
                          setCadenceType(v as "hourly" | "daily" | "custom")
                        }
                        options={[
                          { value: "hourly", label: "Hourly (0 * * * *)" },
                          { value: "daily", label: "Daily at midnight UTC (0 0 * * *)" },
                          { value: "custom", label: "Custom cron expression" },
                        ]}
                      />
                    </div>

                    <label className="block space-y-1.5">
                      <span className="text-xs font-medium text-foreground">Max files per run</span>
                      <Select
                        value={String(maxFiles)}
                        onValueChange={(v) => setMaxFiles(Number(v))}
                        options={Array.from({ length: 10 }, (_, i) => ({
                          value: String(i + 1),
                          label: `${i + 1} ${i === 0 ? "file" : "files"} per run`,
                        }))}
                      />
                    </label>
                  </div>

                  {cadenceType === "custom" && (
                    <label className="block space-y-1.5">
                      <span className="text-xs font-medium text-foreground">Cron expression</span>
                      <Input
                        value={customCron}
                        onChange={(e) => setCustomCron(e.target.value)}
                        placeholder="0 * * * *"
                        spellCheck={false}
                      />
                      <span className="block text-2xs text-muted">
                        {cronToEnglish(customCron)}
                      </span>
                    </label>
                  )}
                  <span className="block text-2xs text-muted">
                    Each new file in the folder is taken up once (the first creates the table, the rest append).
                  </span>
                </div>
              )}
            </div>

            {/* Validation notice if any */}
            {!validation.valid && (targetTable.trim() || volumePath.trim() || url.trim()) && (
              <p className="text-2xs text-danger">{validation.error}</p>
            )}

            <DialogFooter>
              <Button
                type="button"
                variant="secondary"
                onClick={() => onOpenChange(false)}
                disabled={submitting}
              >
                Cancel
              </Button>
              <Button
                type="submit"
                variant="primary"
                disabled={!validation.valid || submitting}
              >
                {executionOption === "run_now" ? (
                  <>
                    <Play className="size-3.5" /> Run import
                  </>
                ) : (
                  <>
                    <Calendar className="size-3.5" /> Create schedule
                  </>
                )}
              </Button>
            </DialogFooter>
          </form>
          )}
        </div>
      )}
      </DialogContent>
    </Dialog>
  );
}

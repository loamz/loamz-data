import { useMemo, useRef, useState } from "react";
import {
  ChevronDown,
  ChevronRight,
  Copy,
  ExternalLink,
  RotateCw,
  XCircle,
} from "lucide-react";
import { Button, toast } from "@/design";
import type { PipelineRun, PipelineRunState, PipelineStep, PipelineStepRun, PipelineStepState } from "@/api";
import * as api from "@/api";
import { useLoad } from "@/hooks";
import { PipelineStatusBadge } from "./PipelineBits";
import { span } from "@/components/RunBits";
import { when } from "@/format";
import { shortId } from "@/kinds";
import { go } from "@/route";

function barColor(state: PipelineRunState): string {
  switch (state) {
    case "success":
      return "bg-emerald-500 hover:bg-emerald-400";
    case "failed":
      return "bg-rose-500 hover:bg-rose-400";
    case "running":
    case "queued":
    default:
      return "bg-amber-500 hover:bg-amber-400 animate-pulse";
  }
}

function stepSquareColor(state: PipelineStepState): string {
  switch (state) {
    case "success":
      return "bg-emerald-500 hover:bg-emerald-400";
    case "failed":
      return "bg-rose-500 hover:bg-rose-400";
    case "running":
    case "queued":
      return "bg-sky-500 hover:bg-sky-400 animate-pulse";
    case "upstream_failed":
    case "skipped":
      return "bg-zinc-400/70 hover:bg-zinc-400";
    case "none":
    default:
      return "border border-border/70 bg-transparent";
  }
}

function formatDayTick(ms: number): string {
  const d = new Date(ms);
  return d.toLocaleDateString(undefined, { month: "short", day: "numeric" });
}

function formatDateTime(ms?: number | null): string {
  if (!ms) return "—";
  return new Date(ms).toLocaleString(undefined, {
    month: "short",
    day: "numeric",
    hour: "2-digit",
    minute: "2-digit",
    second: "2-digit",
  });
}

function formatTrigger(trigger: string): string {
  switch (trigger) {
    case "schedule":
      return "By scheduler";
    case "manual":
      return "Manually";
    case "api":
      return "API";
    case "backfill":
      return "Backfill";
    default:
      return trigger;
  }
}
type HoverTarget = {
  run: PipelineRun;
  step?: PipelineStepRun;
  x: number;
  y: number;
};

/** Why a failed step failed, where one is looking: the step's own run holds the message (and hides it from who may not see its inputs). */
function StepError({ ws, runId }: { ws: string; runId: string }) {
  const loaded = useLoad(() => api.run(ws, runId), `${ws}:${runId}`);
  if (!loaded.data?.error) return null;
  return (
    <pre role="alert" className="max-h-40 w-full basis-full overflow-auto whitespace-pre-wrap rounded-md bg-danger/10 p-2 font-mono text-2xs text-danger">
      {loaded.data.error}
    </pre>
  );
}

export function PipelineRunsTab({
  ws,
  pipelineId,
  steps: definitionSteps = [],
  runs,
  loading,
  onReload,
}: {
  ws: string;
  pipelineId: string;
  steps?: PipelineStep[];
  runs: PipelineRun[];
  loading?: boolean;
  onReload: () => void;
}) {
  const [expandedRunIds, setExpandedRunIds] = useState<Set<string>>(new Set());
  const [selectedRunId, setSelectedRunId] = useState<string | undefined>(undefined);
  const [selectedFailed, setSelectedFailed] = useState<{ run: PipelineRun; step: PipelineStepRun } | null>(null);
  const [hover, setHover] = useState<HoverTarget | null>(null);
  const [busyAction, setBusyAction] = useState<string | null>(null);
  const gridRef = useRef<HTMLDivElement>(null);

  const toggleExpand = (runId: string) => {
    setExpandedRunIds((prev) => {
      const next = new Set(prev);
      if (next.has(runId)) next.delete(runId);
      else next.add(runId);
      return next;
    });
  };

  const handleCancelRun = async (runId: string) => {
    setBusyAction(`cancel-${runId}`);
    try {
      await api.cancelPipelineRun(ws, pipelineId, runId);
      toast.success("Run cancelled");
      onReload();
    } catch (e) {
      toast.error("Could not cancel run", (e as Error).message);
    } finally {
      setBusyAction(null);
    }
  };

  const handleRetryStep = async (runId: string, stepId: string) => {
    setBusyAction(`retry-${runId}-${stepId}`);
    try {
      await api.retryPipelineStep(ws, pipelineId, runId, stepId);
      toast.success("Step retry requested");
      setSelectedFailed(null);
      onReload();
    } catch (e) {
      toast.error("Could not retry step", (e as Error).message);
    } finally {
      setBusyAction(null);
    }
  };

  // Oldest to newest left-to-right (up to last 30 runs)
  const gridRuns = useMemo(() => [...runs].reverse().slice(-30), [runs]);

  const stepIds = useMemo(() => {
    const ordered: string[] = [];
    const seen = new Set<string>();
    for (const s of definitionSteps) {
      if (!seen.has(s.id)) {
        seen.add(s.id);
        ordered.push(s.id);
      }
    }
    for (const r of gridRuns) {
      for (const s of r.steps ?? []) {
        if (!seen.has(s.id)) {
          seen.add(s.id);
          ordered.push(s.id);
        }
      }
    }
    return ordered;
  }, [definitionSteps, gridRuns]);

  const { maxDuration, medianDuration } = useMemo(() => {
    const durations = gridRuns.map((r) => Math.max(r.duration_ms, 0)).filter((d) => d > 0);
    const maxD = Math.max(...durations, 1000);
    if (durations.length === 0) return { maxDuration: maxD, medianDuration: null as number | null };
    const sorted = [...durations].sort((a, b) => a - b);
    const mid = Math.floor(sorted.length / 2);
    const med = sorted.length % 2 === 0 ? (sorted[mid - 1] + sorted[mid]) / 2 : sorted[mid];
    return { maxDuration: maxD, medianDuration: med };
  }, [gridRuns]);

  const showHover = (e: React.MouseEvent<HTMLElement>, run: PipelineRun, step?: PipelineStepRun) => {
    const box = gridRef.current?.getBoundingClientRect();
    const rect = e.currentTarget.getBoundingClientRect();
    if (!box) return;
    setHover({
      run,
      step,
      x: Math.min(Math.max(rect.left - box.left + rect.width / 2, 130), Math.max(box.width - 140, 140)),
      y: rect.bottom - box.top + 8,
    });
  };

  const medianPct = medianDuration !== null ? Math.max(8, Math.round((medianDuration / maxDuration) * 100)) : null;

  // Date ticks: show label when day changes from previous column (or first/last)
  const dayTicks = useMemo(() => {
    let lastDay = "";
    return gridRuns.map((r, idx) => {
      const day = formatDayTick(r.started_ms);
      if (idx === 0 || day !== lastDay) {
        lastDay = day;
        return day;
      }
      return "";
    });
  }, [gridRuns]);

  return (
    <div className="space-y-6">
      {/* Unified Duration + Steps × Runs grid (borderless, oldest -> newest) */}
      {runs.length > 0 && (
        <div
          ref={gridRef}
          className="relative"
          onMouseLeave={() => setHover(null)}
        >
          <div className="overflow-x-auto pb-2">
            <div
              className="grid min-w-max items-end gap-x-2"
              // Names stay at the left; the empty space is between them and the runs, so the newest run is at the right edge.
              style={{ gridTemplateColumns: `160px minmax(0,1fr) repeat(${gridRuns.length}, 22px)` }}
            >
              {/* Date ticks on top (Databricks style) */}
              <div className="pb-1.5 pr-3 text-2xs font-medium text-muted">Run total duration</div>
              <div />
              {gridRuns.map((run, idx) => (
                <div
                  key={`tick-${run.id}`}
                  title={formatDateTime(run.started_ms)}
                  // The label ends at its column and may run left of it, so the newest one is never cut off at the edge.
                  className="flex justify-end pb-1.5 text-[10px] leading-none text-muted whitespace-nowrap"
                >
                  {dayTicks[idx]}
                </div>
              ))}

              {/* Duration bars row */}
              <div className="flex h-24 flex-col justify-between pr-3 text-2xs text-muted">
                <span>{span(maxDuration)}</span>
                {medianDuration !== null && (
                  <span className="truncate" title={`Usual duration: ${span(medianDuration)}`}>
                    ~{span(medianDuration)}
                  </span>
                )}
                <span className="font-medium text-foreground">Tasks</span>
              </div>

              <div className="h-24 border-b border-border" />

              <div
                className="relative col-span-full col-start-3 grid h-24 items-end gap-x-2 border-b border-border pb-1"
                style={{ gridTemplateColumns: `repeat(${gridRuns.length}, 22px)` }}
              >
                {medianPct !== null && (
                  <div
                    className="pointer-events-none absolute inset-x-0 border-t border-dashed border-muted-foreground/40"
                    style={{ bottom: `${medianPct}%` }}
                    aria-hidden
                  />
                )}
                {gridRuns.map((r) => {
                  const ms = Math.max(r.duration_ms, 0);
                  const heightPct = Math.max(8, Math.round((ms / maxDuration) * 100));
                  const isSelected = selectedRunId === r.id;
                  return (
                    <button
                      key={`bar-${r.id}`}
                      type="button"
                      aria-label={`Run ${r.state}, ${span(ms)}`}
                      onMouseEnter={(e) => showHover(e, r)}
                      onClick={() => {
                        setSelectedRunId(r.id);
                        setExpandedRunIds((prev) => new Set(prev).add(r.id));
                      }}
                      style={{ height: `${heightPct}%` }}
                      className={`w-3.5 justify-self-center cursor-pointer rounded-t-[3px] transition-all ${barColor(r.state)} ${
                        isSelected ? "ring-2 ring-foreground ring-offset-1 ring-offset-background" : ""
                      }`}
                    />
                  );
                })}
              </div>

              {/* Step rows directly aligned under the same run columns */}
              {stepIds.map((stepId) => (
                <div key={`row-${stepId}`} className="contents">
                  <div className="truncate border-b border-border/40 py-1.5 pr-3 font-mono text-xs text-foreground" title={stepId}>
                    {stepId}
                  </div>
                  <div className="self-stretch border-b border-border/40" />
                  {gridRuns.map((run) => {
                    const stepRun = run.steps?.find((s) => s.id === stepId);
                    const state: PipelineStepState = stepRun?.state ?? "none";
                    const isSelectedCell =
                      selectedFailed?.run.id === run.id && selectedFailed?.step.id === stepId;
                    return (
                      <div key={`${stepId}-${run.id}`} className="flex items-center justify-center border-b border-border/40 py-1.5">
                        {stepRun ? (
                          <button
                            type="button"
                            aria-label={`${stepId}: ${state}`}
                            onMouseEnter={(e) => showHover(e, run, stepRun)}
                            onClick={() => {
                              setSelectedRunId(run.id);
                              if (state === "failed" || state === "upstream_failed") {
                                setSelectedFailed({ run, step: stepRun });
                              } else if (stepRun.loamz_run_id) {
                                go({ screen: "run", ws, id: stepRun.loamz_run_id });
                              }
                            }}
                            className={`size-3.5 cursor-pointer rounded-[3px] transition-transform hover:scale-110 ${stepSquareColor(state)} ${
                              isSelectedCell ? "ring-2 ring-foreground ring-offset-1 ring-offset-background" : ""
                            }`}
                          />
                        ) : (
                          <span
                            onMouseEnter={(e) => showHover(e, run)}
                            className="block size-3.5 rounded-[3px] border border-border/50 bg-transparent"
                            aria-hidden
                          />
                        )}
                      </div>
                    );
                  })}
                </div>
              ))}
            </div>
          </div>

          {/* Hover card (Databricks-style) */}
          {hover && (
            <div
              onMouseEnter={() => setHover(hover)}
              style={{ left: hover.x, top: hover.y, transform: "translateX(-50%)" }}
              className="loamz-pop-in absolute z-30 w-72 rounded-xl border border-border bg-card p-3.5 text-xs shadow-lg"
            >
              <div className="flex items-start justify-between gap-2 border-b border-border pb-2">
                <div className="min-w-0">
                  <p className="truncate font-semibold text-foreground">
                    {hover.step ? hover.step.id : "Pipeline run"}
                  </p>
                  <div className="mt-0.5 flex items-center gap-1.5 font-mono text-2xs text-muted">
                    <span className="truncate">Run #{runs.length - runs.findIndex((r) => r.id === hover.run.id)}</span>
                    <button
                      type="button"
                      aria-label="Copy run id"
                      onClick={() => {
                        void navigator.clipboard.writeText(hover.run.id);
                        toast.success("Copied run ID");
                      }}
                      className="cursor-pointer rounded p-0.5 text-muted hover:text-foreground"
                    >
                      <Copy className="size-3" />
                    </button>
                  </div>
                </div>
                <PipelineStatusBadge state={hover.step ? hover.step.state : hover.run.state} />
              </div>

              <div className="mt-2.5 space-y-1.5 text-2xs">
                <div className="flex justify-between gap-2">
                  <span className="text-muted">Started</span>
                  <span className="text-foreground">
                    {formatDateTime(hover.step?.started_ms ?? hover.run.started_ms)}
                  </span>
                </div>
                <div className="flex justify-between gap-2">
                  <span className="text-muted">Ended</span>
                  <span className="text-foreground">
                    {formatDateTime(hover.step?.finished_ms ?? hover.run.finished_ms)}
                  </span>
                </div>
                <div className="space-y-1">
                  <div className="flex justify-between gap-2">
                    <span className="text-muted">Duration</span>
                    <span className="font-mono text-foreground">
                      {hover.run.duration_ms >= 0 ? span(hover.run.duration_ms) : "—"}
                    </span>
                  </div>
                  <div className="h-1.5 w-full overflow-hidden rounded-full bg-border">
                    <div
                      className="h-full rounded-full bg-foreground/70"
                      style={{
                        width: `${Math.min(100, Math.max(6, Math.round((Math.max(hover.run.duration_ms, 0) / maxDuration) * 100)))}%`,
                      }}
                    />
                  </div>
                </div>
                <div className="flex justify-between gap-2">
                  <span className="text-muted">Trigger</span>
                  <span className="capitalize text-foreground">{hover.run.trigger}</span>
                </div>
                {hover.run.params && Object.keys(hover.run.params).length > 0 && (
                  <div className="border-t border-border pt-1.5">
                    <span className="text-muted">Parameters</span>
                    <div className="mt-1 space-y-0.5 font-mono text-2xs text-foreground">
                      {Object.entries(hover.run.params).map(([k, v]) => (
                        <div key={k} className="flex justify-between gap-2 truncate">
                          <span className="text-muted">{k}</span>
                          <span className="truncate">{String(v)}</span>
                        </div>
                      ))}
                    </div>
                  </div>
                )}
              </div>
            </div>
          )}

          {/* Action bar when clicking a failed (red) square */}
          {selectedFailed && (
            <div className="mt-3 flex flex-wrap items-center justify-between gap-3 rounded-lg border border-border bg-card px-3.5 py-2.5 text-xs">
              <div className="flex flex-wrap items-center gap-2.5">
                <PipelineStatusBadge state={selectedFailed.step.state} />
                <span className="font-mono font-semibold text-foreground">{selectedFailed.step.id}</span>
                <span className="text-muted">· {when(selectedFailed.run.started_ms)}</span>
              </div>
              <div className="flex items-center gap-2">
                {selectedFailed.step.loamz_run_id && (
                  <Button
                    variant="secondary"
                    size="sm"
                    onClick={() => go({ screen: "run", ws, id: selectedFailed.step.loamz_run_id! })}
                  >
                    <ExternalLink className="size-4" /> Open run
                  </Button>
                )}
                <Button
                  variant="primary"
                  size="sm"
                  disabled={busyAction === `retry-${selectedFailed.run.id}-${selectedFailed.step.id}`}
                  onClick={() => void handleRetryStep(selectedFailed.run.id, selectedFailed.step.id)}
                >
                  <RotateCw className="size-4" /> Retry step
                </Button>
              </div>
            </div>
          )}
        </div>
      )}

      {/* Run History */}
      <div className="space-y-3">
        <div className="flex items-center justify-between">
          <h3 className="text-sm font-semibold text-foreground">Run History</h3>
          <span className="text-xs text-muted">{runs.length} {runs.length === 1 ? "run" : "runs"}</span>
        </div>

        {runs.length === 0 ? (
          <div className="py-10 text-center text-xs text-muted">
            {loading ? "Loading runs…" : "No runs recorded yet for this pipeline."}
          </div>
        ) : (
          <div className="divide-y divide-border border-t border-border">
            {runs.map((run, idx) => {
              const isExpanded = expandedRunIds.has(run.id);
              const isSelected = selectedRunId === run.id;
              const runNum = runs.length - idx;
              const paramCount = run.params ? Object.keys(run.params).length : 0;

              return (
                <div key={run.id} className={isSelected ? "bg-card/60" : ""}>
                  <div
                    onClick={() => toggleExpand(run.id)}
                    className="flex h-10 cursor-pointer items-center justify-between px-2 hover:bg-card-hover/60 text-xs transition-colors"
                  >
                    <div className="flex min-w-0 items-center gap-3">
                      <button
                        type="button"
                        aria-label={isExpanded ? "Collapse" : "Expand"}
                        onClick={(e) => {
                          e.stopPropagation();
                          toggleExpand(run.id);
                        }}
                        className="p-1 text-muted hover:text-foreground"
                      >
                        {isExpanded ? <ChevronDown className="size-4" /> : <ChevronRight className="size-4" />}
                      </button>
                      <PipelineStatusBadge state={run.state} />
                      <span className="font-medium text-foreground whitespace-nowrap">{formatDateTime(run.started_ms)}</span>
                      <span className="font-mono text-2xs text-muted whitespace-nowrap">#{runNum}</span>
                      <span className="text-muted whitespace-nowrap">· {formatTrigger(run.trigger)}</span>
                      {paramCount > 0 && (
                        <span className="rounded border border-border px-1.5 py-0.5 text-2xs text-muted">
                          {paramCount} {paramCount === 1 ? "param" : "params"}
                        </span>
                      )}
                    </div>

                    <div className="flex items-center gap-6">
                      <span className="text-muted whitespace-nowrap" title={formatDateTime(run.started_ms)}>
                        {when(run.started_ms)}
                      </span>
                      <span className="font-mono text-foreground min-w-[60px] text-right">
                        {run.duration_ms >= 0 ? span(run.duration_ms) : "—"}
                      </span>
                      <div className="min-w-[80px] text-right">
                        {(run.state === "running" || run.state === "queued") && (
                          <Button
                            variant="secondary"
                            size="sm"
                            disabled={busyAction === `cancel-${run.id}`}
                            onClick={(e) => {
                              e.stopPropagation();
                              void handleCancelRun(run.id);
                            }}
                          >
                            <XCircle className="size-4 text-danger" /> Cancel
                          </Button>
                        )}
                      </div>
                    </div>
                  </div>

                  {isExpanded && (
                    <div className="border-t border-border bg-background/40 px-8 py-3">
                      <div className="text-2xs font-semibold uppercase tracking-wider text-muted mb-2">
                        Steps ({run.steps?.length ?? 0})
                      </div>
                      {!run.steps || run.steps.length === 0 ? (
                        <p className="text-xs text-muted">No step executions recorded for this run.</p>
                      ) : (
                        <div className="space-y-2">
                          {run.steps.map((s) => (
                            <div
                              key={s.id}
                              className="flex flex-wrap items-center justify-between gap-2 rounded-lg border border-border bg-card p-2.5 text-xs"
                            >
                              <div className="flex items-center gap-3">
                                <PipelineStatusBadge state={s.state} />
                                <span className="font-mono font-medium text-foreground">{s.id}</span>
                                <span className="text-2xs text-muted">
                                  {s.tries > 1 ? `Attempt ${s.tries}` : "1 attempt"}
                                </span>
                              </div>

                              <div className="flex items-center gap-4">
                                {s.loamz_run_id ? (
                                  <button
                                    type="button"
                                    onClick={() => go({ screen: "run", ws, id: s.loamz_run_id! })}
                                    className="inline-flex cursor-pointer items-center gap-1 font-mono text-xs text-foreground hover:underline"
                                  >
                                    <span>Run {shortId(s.loamz_run_id)}</span>
                                    <ExternalLink className="size-4" />
                                  </button>
                                ) : (
                                  <span className="text-muted text-2xs">No run ID</span>
                                )}

                                {(s.state === "failed" || s.state === "upstream_failed") && (
                                  <Button
                                    variant="secondary"
                                    size="sm"
                                    disabled={busyAction === `retry-${run.id}-${s.id}`}
                                    onClick={() => void handleRetryStep(run.id, s.id)}
                                  >
                                    <RotateCw className="size-4" /> Retry step
                                  </Button>
                                )}
                              </div>
                              {s.state === "failed" && s.loamz_run_id && <StepError ws={ws} runId={s.loamz_run_id} />}
                            </div>
                          ))}
                        </div>
                      )}
                    </div>
                  )}
                </div>
              );
            })}
          </div>
        )}
      </div>
    </div>
  );
}

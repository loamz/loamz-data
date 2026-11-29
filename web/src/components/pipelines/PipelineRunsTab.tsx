import { useMemo, useState } from "react";
import {
  ChevronDown,
  ChevronRight,
  ExternalLink,
  RotateCw,
  XCircle,
} from "lucide-react";
import { Button, Tooltip, TooltipProvider, toast } from "@/design";
import type { PipelineRun, PipelineStep, PipelineStepRun, PipelineStepState } from "@/api";
import * as api from "@/api";
import { PipelineStatusBadge } from "./PipelineBits";
import { PipelineDurationChart } from "./PipelineDurationChart";
import { span } from "@/components/RunBits";
import { when } from "@/format";
import { shortId } from "@/kinds";
import { go } from "@/route";

function stepCellColor(state: PipelineStepState): string {
  switch (state) {
    case "success":
      return "bg-emerald-500 hover:bg-emerald-400";
    case "failed":
    case "upstream_failed":
      return "bg-rose-500 hover:bg-rose-400";
    case "running":
    case "queued":
      return "bg-sky-500 hover:bg-sky-400 animate-pulse";
    case "skipped":
    case "none":
    default:
      return "bg-zinc-400/40 hover:bg-zinc-400/60";
  }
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
  const [selectedCell, setSelectedCell] = useState<{ run: PipelineRun; step: PipelineStepRun } | null>(null);
  const [busyAction, setBusyAction] = useState<string | null>(null);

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
      onReload();
    } catch (e) {
      toast.error("Could not retry step", (e as Error).message);
    } finally {
      setBusyAction(null);
    }
  };

  const gridRuns = useMemo(() => runs.slice(0, 14), [runs]);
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

  return (
    <div className="space-y-6">
      <PipelineDurationChart
        runs={runs}
        selectedRunId={selectedRunId}
        onSelectRun={(r) => {
          setSelectedRunId(r.id);
          setExpandedRunIds((prev) => new Set(prev).add(r.id));
        }}
      />

      {/* Steps × Runs matrix */}
      {runs.length > 0 && stepIds.length > 0 && (
        <div className="rounded-xl border border-border bg-card p-4 space-y-3">
          <div className="flex items-center justify-between">
            <h3 className="text-sm font-semibold text-foreground">Steps × Runs</h3>
            <span className="text-xs text-muted">Click any cell to open its run or retry a failed step</span>
          </div>

          <TooltipProvider delayDuration={150}>
            <div className="overflow-x-auto">
              <table className="w-full border-collapse text-xs">
                <thead>
                  <tr className="border-b border-border text-muted">
                    <th className="py-2 pr-4 text-left font-medium">Step</th>
                    {gridRuns.map((run) => (
                      <th key={run.id} className="px-1.5 py-2 text-center font-mono font-normal">
                        <Tooltip label={`${shortId(run.id)} · ${run.trigger} · ${when(run.started_ms)}`}>
                          <button
                            type="button"
                            onClick={() => {
                              setSelectedRunId(run.id);
                              setExpandedRunIds((prev) => new Set(prev).add(run.id));
                            }}
                            className="cursor-pointer rounded px-1 py-0.5 text-2xs hover:bg-card-hover hover:text-foreground"
                          >
                            {shortId(run.id).slice(0, 4)}
                          </button>
                        </Tooltip>
                      </th>
                    ))}
                  </tr>
                </thead>
                <tbody className="divide-y divide-border/60">
                  {stepIds.map((stepId) => (
                    <tr key={stepId}>
                      <td className="py-2 pr-4 font-mono font-medium text-foreground whitespace-nowrap">
                        {stepId}
                      </td>
                      {gridRuns.map((run) => {
                        const stepRun = run.steps?.find((s) => s.id === stepId);
                        const state: PipelineStepState = stepRun?.state ?? "none";
                        const isSelectedCell =
                          selectedCell?.run.id === run.id && selectedCell?.step.id === stepId;
                        return (
                          <td key={`${stepId}-${run.id}`} className="px-1.5 py-2 text-center">
                            {stepRun ? (
                              <Tooltip
                                label={`${stepId} · ${state}${stepRun.loamz_run_id ? " (click to open run)" : ""}`}
                              >
                                <button
                                  type="button"
                                  aria-label={`${stepId} in ${shortId(run.id)}: ${state}`}
                                  onClick={() => {
                                    setSelectedCell({ run, step: stepRun });
                                    if (stepRun.loamz_run_id && state !== "failed" && state !== "upstream_failed") {
                                      go({ screen: "run", ws, id: stepRun.loamz_run_id });
                                    }
                                  }}
                                  className={`mx-auto block size-4 cursor-pointer rounded-sm transition-transform hover:scale-110 ${stepCellColor(state)} ${
                                    isSelectedCell ? "ring-2 ring-foreground ring-offset-1 ring-offset-background" : ""
                                  }`}
                                />
                              </Tooltip>
                            ) : (
                              <span className="mx-auto block size-4 rounded-sm bg-border/40" aria-hidden />
                            )}
                          </td>
                        );
                      })}
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          </TooltipProvider>

          {selectedCell && (
            <div className="flex flex-wrap items-center justify-between gap-3 rounded-lg border border-border bg-background px-3 py-2 text-xs">
              <div className="flex flex-wrap items-center gap-2.5">
                <PipelineStatusBadge state={selectedCell.step.state} />
                <span className="font-mono font-semibold text-foreground">{selectedCell.step.id}</span>
                <span className="text-muted">in run {shortId(selectedCell.run.id)}</span>
                <span className="text-muted">· {when(selectedCell.run.started_ms)}</span>
              </div>
              <div className="flex items-center gap-2">
                {selectedCell.step.loamz_run_id && (
                  <Button
                    variant="secondary"
                    size="sm"
                    onClick={() => go({ screen: "run", ws, id: selectedCell.step.loamz_run_id! })}
                  >
                    <ExternalLink className="size-4" /> Open run
                  </Button>
                )}
                {(selectedCell.step.state === "failed" || selectedCell.step.state === "upstream_failed") && (
                  <Button
                    variant="secondary"
                    size="sm"
                    disabled={busyAction === `retry-${selectedCell.run.id}-${selectedCell.step.id}`}
                    onClick={() => void handleRetryStep(selectedCell.run.id, selectedCell.step.id)}
                  >
                    <RotateCw className="size-4" /> Retry step
                  </Button>
                )}
                {(selectedCell.run.state === "running" || selectedCell.run.state === "queued") && (
                  <Button
                    variant="secondary"
                    size="sm"
                    disabled={busyAction === `cancel-${selectedCell.run.id}`}
                    onClick={() => void handleCancelRun(selectedCell.run.id)}
                  >
                    <XCircle className="size-4 text-danger" /> Cancel run
                  </Button>
                )}
              </div>
            </div>
          )}
        </div>
      )}

      {/* Run History */}
      <div className="space-y-3">
        <div className="flex items-center justify-between">
          <h3 className="text-sm font-semibold text-foreground">Run History</h3>
          <span className="text-xs text-muted">{runs.length} runs</span>
        </div>

        {runs.length === 0 ? (
          <div className="py-10 text-center text-xs text-muted">
            {loading ? "Loading runs…" : "No runs recorded yet for this pipeline."}
          </div>
        ) : (
          <div className="divide-y divide-border border-t border-border">
            {runs.map((run) => {
              const isExpanded = expandedRunIds.has(run.id);
              const isSelected = selectedRunId === run.id;

              return (
                <div key={run.id} className={isSelected ? "bg-card/60" : ""}>
                  <div
                    onClick={() => toggleExpand(run.id)}
                    className="flex cursor-pointer items-center justify-between px-2 py-3 hover:bg-card-hover/60 text-xs transition-colors"
                  >
                    <div className="flex items-center gap-3">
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
                      <span className="font-mono font-medium text-foreground">{shortId(run.id)}</span>
                      <span className="text-muted capitalize">· {run.trigger}</span>
                    </div>

                    <div className="flex items-center gap-6">
                      <span className="text-muted">{when(run.started_ms)}</span>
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
                              className="flex items-center justify-between rounded-lg border border-border bg-card p-2.5 text-xs"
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

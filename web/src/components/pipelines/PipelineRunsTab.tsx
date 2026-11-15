import { useState } from "react";
import {
  ChevronDown,
  ChevronRight,
  ExternalLink,
  RotateCw,
  XCircle,
} from "lucide-react";
import { Button, DataTable, toast, type Column } from "@/design";
import type { PipelineRun, PipelineStepRun } from "@/api";
import * as api from "@/api";
import { PipelineStatusBadge } from "./PipelineBits";
import { PipelineDurationChart } from "./PipelineDurationChart";
import { span } from "@/components/RunBits";
import { when } from "@/format";
import { shortId } from "@/kinds";
import { go } from "@/route";

export function PipelineRunsTab({
  ws,
  pipelineId,
  runs,
  loading,
  onReload,
}: {
  ws: string;
  pipelineId: string;
  runs: PipelineRun[];
  loading?: boolean;
  onReload: () => void;
}) {
  const [expandedRunIds, setExpandedRunIds] = useState<Set<string>>(new Set());
  const [selectedRunId, setSelectedRunId] = useState<string | undefined>(undefined);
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
      toast.success("Step retry requested", "Airflow clears the step and its downstream dependencies.");
      onReload();
    } catch (e) {
      toast.error("Could not retry step", (e as Error).message);
    } finally {
      setBusyAction(null);
    }
  };

  const columns: Column<PipelineRun>[] = [
    {
      key: "expand",
      header: "",
      width: "fit",
      cell: (r) => (
        <button
          type="button"
          aria-label={expandedRunIds.has(r.id) ? "Collapse steps" : "Expand steps"}
          onClick={(e) => {
            e.stopPropagation();
            toggleExpand(r.id);
          }}
          className="rounded p-1 text-muted hover:bg-card-hover hover:text-foreground"
        >
          {expandedRunIds.has(r.id) ? (
            <ChevronDown className="size-4" />
          ) : (
            <ChevronRight className="size-4" />
          )}
        </button>
      ),
    },
    {
      key: "state",
      header: "Status",
      cell: (r) => <PipelineStatusBadge state={r.state} />,
    },
    {
      key: "id",
      header: "Run ID",
      cell: (r) => (
        <span className="font-mono text-xs text-foreground font-medium">
          {shortId(r.id)}
        </span>
      ),
    },
    {
      key: "trigger",
      header: "Trigger",
      cell: (r) => <span className="capitalize text-xs text-muted">{r.trigger}</span>,
    },
    {
      key: "started_ms",
      header: "Started",
      cell: (r) => <span className="text-xs text-muted">{when(r.started_ms)}</span>,
    },
    {
      key: "duration",
      header: "Duration",
      align: "right",
      cell: (r) => (
        <span className="text-xs text-foreground font-mono">
          {r.duration_ms >= 0 ? span(r.duration_ms) : "—"}
        </span>
      ),
    },
    {
      key: "actions",
      header: "",
      align: "right",
      cell: (r) => {
        if (r.state === "running" || r.state === "queued") {
          return (
            <Button
              variant="secondary"
              size="sm"
              disabled={busyAction === `cancel-${r.id}`}
              onClick={(e) => {
                e.stopPropagation();
                void handleCancelRun(r.id);
              }}
            >
              <XCircle className="size-3 text-danger" /> Cancel
            </Button>
          );
        }
        return null;
      },
    },
  ];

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

      <div className="rounded-xl border border-border bg-card overflow-hidden">
        <div className="p-4 border-b border-border flex items-center justify-between">
          <h3 className="text-sm font-semibold text-foreground">Run History</h3>
          <span className="text-xs text-muted">{runs.length} runs</span>
        </div>

        {runs.length === 0 ? (
          <div className="p-8 text-center text-xs text-muted">
            {loading ? "Loading runs…" : "No runs recorded yet for this pipeline."}
          </div>
        ) : (
          <div className="divide-y divide-border">
            {runs.map((run) => {
              const isExpanded = expandedRunIds.has(run.id);
              const isSelected = selectedRunId === run.id;

              return (
                <div key={run.id} className={isSelected ? "bg-primary/5" : ""}>
                  <div
                    onClick={() => toggleExpand(run.id)}
                    className="flex cursor-pointer items-center justify-between px-4 py-3 hover:bg-card-hover text-xs transition-colors"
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
                            <XCircle className="size-3 text-danger" /> Cancel
                          </Button>
                        )}
                      </div>
                    </div>
                  </div>

                  {isExpanded && (
                    <div className="border-t border-border bg-background/50 px-8 py-3">
                      <div className="text-2xs font-semibold uppercase tracking-wider text-muted mb-2">
                        Steps ({run.steps?.length ?? 0})
                      </div>
                      {(!run.steps || run.steps.length === 0) ? (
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
                                    className="inline-flex items-center gap-1 font-mono text-accent hover:underline text-2xs"
                                  >
                                    Loamz run: {s.loamz_run_id}
                                    <ExternalLink className="size-3" />
                                  </button>
                                ) : (
                                  <span className="text-2xs text-muted">No Loamz run</span>
                                )}

                                {(s.state === "failed" || s.state === "upstream_failed") && (
                                  <Button
                                    variant="secondary"
                                    size="sm"
                                    disabled={busyAction === `retry-${run.id}-${s.id}`}
                                    onClick={() => void handleRetryStep(run.id, s.id)}
                                  >
                                    <RotateCw className="size-3" /> Retry step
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

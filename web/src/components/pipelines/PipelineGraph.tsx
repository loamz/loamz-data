import { useState, useMemo } from "react";
import {
  Database,
  FileCode,
  TerminalSquare,
  Upload,
  ArrowRight,
  ExternalLink,
  X,
  RotateCw,
} from "lucide-react";
import { Badge, Button } from "@/design";
import type { PipelineDefinition, PipelineStep, PipelineRun, PipelineStepRun } from "@/api";
import { PipelineStatusBadge, pipelineRunColor } from "./PipelineBits";
import { span } from "@/components/RunBits";
import { when } from "@/format";
import { go } from "@/route";

/**
 * Computes topological depth for each step in a pipeline.
 * Steps with no dependencies are at depth 0.
 * A step with dependencies is placed at depth 1 + max(depth of dependencies).
 */
export function computeStepDepths(steps: PipelineStep[]): Map<string, number> {
  const depths = new Map<string, number>();
  const stepMap = new Map<string, PipelineStep>();
  for (const s of steps) {
    stepMap.set(s.id, s);
  }

  function getDepth(id: string, visited = new Set<string>()): number {
    if (depths.has(id)) return depths.get(id)!;
    if (visited.has(id)) return 0; // prevent cycle crash
    visited.add(id);

    const step = stepMap.get(id);
    if (!step || !step.needs || step.needs.length === 0) {
      depths.set(id, 0);
      return 0;
    }

    let maxNeedDepth = 0;
    for (const needId of step.needs) {
      maxNeedDepth = Math.max(maxNeedDepth, getDepth(needId, new Set(visited)));
    }
    const d = maxNeedDepth + 1;
    depths.set(id, d);
    return d;
  }

  for (const s of steps) {
    getDepth(s.id);
  }

  return depths;
}

export function kindIcon(kind: PipelineStep["kind"]) {
  switch (kind) {
    case "sql":
      return <TerminalSquare className="size-3.5 text-blue-500" />;
    case "job":
      return <FileCode className="size-3.5 text-amber-500" />;
    case "import":
      return <Upload className="size-3.5 text-emerald-500" />;
    default:
      return <Database className="size-3.5 text-zinc-500" />;
  }
}

export function PipelineGraph({
  ws,
  definition,
  latestRun,
  onRetryStep,
}: {
  ws: string;
  definition: PipelineDefinition;
  latestRun?: PipelineRun | null;
  onRetryStep?: (stepId: string) => void;
}) {
  const [selectedStepId, setSelectedStepId] = useState<string | null>(null);

  const steps = definition.steps ?? [];
  const depths = useMemo(() => computeStepDepths(steps), [steps]);

  // Map step run info by step id
  const stepRunMap = useMemo(() => {
    const map = new Map<string, PipelineStepRun>();
    if (latestRun?.steps) {
      for (const sr of latestRun.steps) {
        map.set(sr.id, sr);
      }
    }
    return map;
  }, [latestRun]);

  // Group steps by depth
  const columns = useMemo(() => {
    const cols = new Map<number, PipelineStep[]>();
    for (const s of steps) {
      const d = depths.get(s.id) ?? 0;
      const list = cols.get(d) ?? [];
      list.push(s);
      cols.set(d, list);
    }
    return Array.from(cols.entries()).sort(([a], [b]) => a - b);
  }, [steps, depths]);

  const selectedStep = steps.find((s) => s.id === selectedStepId);
  const selectedStepRun = selectedStepId ? stepRunMap.get(selectedStepId) : undefined;

  return (
    <div className="relative flex flex-col gap-4 rounded-xl border border-border bg-card p-6">
      <div className="flex items-center justify-between">
        <div>
          <h3 className="text-sm font-semibold text-foreground">Pipeline Dependency Graph</h3>
          <p className="text-xs text-muted">
            Steps execute from left to right. Nodes are colored by latest run status.
          </p>
        </div>
        {latestRun && (
          <div className="flex items-center gap-2 text-xs text-muted">
            <span>Latest run:</span>
            <PipelineStatusBadge state={latestRun.state} />
          </div>
        )}
      </div>

      {steps.length === 0 ? (
        <div className="flex h-48 items-center justify-center text-xs text-muted">
          No steps defined in this pipeline.
        </div>
      ) : (
        <div className="flex min-h-[300px] items-start gap-12 overflow-x-auto py-6 px-4">
          {columns.map(([depth, colSteps], colIdx) => (
            <div key={depth} className="flex flex-col items-center gap-6">
              <div className="text-2xs font-semibold tracking-wider uppercase text-muted">
                Stage {depth + 1}
              </div>
              <div className="flex flex-col gap-4">
                {colSteps.map((step) => {
                  const sRun = stepRunMap.get(step.id);
                  const isSelected = selectedStepId === step.id;
                  const state = sRun?.state ?? "none";
                  const durationMs = sRun?.finished_ms && sRun?.started_ms ? sRun.finished_ms - sRun.started_ms : 0;

                  return (
                    <button
                      key={step.id}
                      type="button"
                      onClick={() => setSelectedStepId(step.id)}
                      className={`relative flex min-w-[180px] max-w-[220px] flex-col rounded-lg border p-3 text-left transition-all hover:shadow-md focus:outline-none ${
                        isSelected
                          ? "border-primary bg-primary/5 ring-2 ring-primary"
                          : "border-border bg-background hover:border-border-hover"
                      }`}
                    >
                      <div className="mb-2 flex items-center justify-between gap-1">
                        <div className="flex items-center gap-1.5 truncate">
                          {kindIcon(step.kind)}
                          <span className="truncate font-mono text-xs font-medium text-foreground">
                            {step.id}
                          </span>
                        </div>
                        <Badge tone="neutral" className="px-1 text-2xs uppercase">
                          {step.kind}
                        </Badge>
                      </div>

                      <div className="flex items-center justify-between text-xs">
                        <PipelineStatusBadge state={state} />
                        {durationMs > 0 ? (
                          <span className="text-2xs text-muted">{span(durationMs)}</span>
                        ) : null}
                      </div>

                      {step.needs && step.needs.length > 0 && (
                        <div className="mt-2 truncate text-2xs text-muted">
                          Needs: {step.needs.join(", ")}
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

      {/* Selected Step Detail Drawer/Modal */}
      {selectedStep && (
        <div className="mt-4 rounded-lg border border-border bg-background p-4 shadow-sm">
          <div className="mb-3 flex items-center justify-between border-b border-border pb-2">
            <div className="flex items-center gap-2">
              {kindIcon(selectedStep.kind)}
              <h4 className="font-mono text-sm font-semibold text-foreground">
                {selectedStep.id}
              </h4>
              <Badge tone="neutral" className="uppercase text-2xs">
                {selectedStep.kind}
              </Badge>
            </div>
            <button
              type="button"
              aria-label="Close step details"
              onClick={() => setSelectedStepId(null)}
              className="rounded p-1 text-muted hover:bg-card-hover hover:text-foreground"
            >
              <X className="size-4" />
            </button>
          </div>

          <div className="grid grid-cols-1 gap-4 text-xs md:grid-cols-2">
            <div>
              <div className="font-semibold text-foreground mb-1">Execution Status</div>
              <div className="space-y-1.5 text-muted">
                <div className="flex items-center gap-2">
                  <span>Status:</span>
                  <PipelineStatusBadge state={selectedStepRun?.state ?? "none"} />
                </div>
                {selectedStepRun?.tries !== undefined && (
                  <div>Attempts: {selectedStepRun.tries}</div>
                )}
                {selectedStepRun?.started_ms && (
                  <div>Started: {when(selectedStepRun.started_ms)}</div>
                )}
                {selectedStepRun?.loamz_run_id && (
                  <div className="flex items-center gap-1.5 pt-1">
                    <span>Loamz Run:</span>
                    <button
                      type="button"
                      onClick={() => go({ screen: "run", ws, id: selectedStepRun.loamz_run_id! })}
                      className="inline-flex items-center gap-1 font-mono text-accent hover:underline"
                    >
                      {selectedStepRun.loamz_run_id}
                      <ExternalLink className="size-3" />
                    </button>
                  </div>
                )}
                {latestRun && (selectedStepRun?.state === "failed" || selectedStepRun?.state === "upstream_failed") && onRetryStep && (
                  <div className="pt-2">
                    <Button
                      variant="secondary"
                      size="sm"
                      onClick={() => onRetryStep(selectedStep.id)}
                    >
                      <RotateCw className="size-3" /> Retry step
                    </Button>
                  </div>
                )}
              </div>
            </div>

            <div>
              <div className="font-semibold text-foreground mb-1">Configuration</div>
              <div className="space-y-1.5 text-muted">
                {selectedStep.needs && selectedStep.needs.length > 0 && (
                  <div>Depends on: <span className="font-mono">{selectedStep.needs.join(", ")}</span></div>
                )}
                {selectedStep.retries !== undefined && (
                  <div>Max retries: {selectedStep.retries}</div>
                )}
                {selectedStep.kind === "sql" && selectedStep.sql && (
                  <div className="mt-2">
                    <span className="font-semibold text-foreground">SQL Statement:</span>
                    <pre className="mt-1 max-h-36 overflow-auto rounded bg-card p-2 font-mono text-2xs text-foreground">
                      {selectedStep.sql}
                    </pre>
                  </div>
                )}
                {selectedStep.kind === "job" && (
                  <div className="mt-2 space-y-1">
                    <div>Script: <span className="font-mono text-foreground">{selectedStep.file}</span></div>
                    {selectedStep.output && (
                      <div>Output Volume: <span className="font-mono text-foreground">{selectedStep.output}</span></div>
                    )}
                  </div>
                )}
                {selectedStep.kind === "import" && (
                  <div className="mt-2 space-y-1">
                    <div>Source File: <span className="font-mono text-foreground">{selectedStep.file}</span></div>
                    <div>Target Table: <span className="font-mono text-foreground">{selectedStep.target}</span></div>
                    {selectedStep.mode && (
                      <div>Import Mode: <span className="font-mono text-foreground">{selectedStep.mode}</span></div>
                    )}
                  </div>
                )}
              </div>
            </div>
          </div>
        </div>
      )}
    </div>
  );
}

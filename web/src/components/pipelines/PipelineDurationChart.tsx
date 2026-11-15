import { Tooltip, TooltipProvider } from "@/design";
import type { PipelineRun } from "@/api";
import { pipelineRunColor } from "./PipelineBits";
import { span } from "@/components/RunBits";
import { when } from "@/format";

export function PipelineDurationChart({
  runs,
  selectedRunId,
  onSelectRun,
}: {
  runs: PipelineRun[];
  selectedRunId?: string;
  onSelectRun?: (r: PipelineRun) => void;
}) {
  // Display oldest to newest from left to right (up to last 30 runs)
  const displayRuns = [...runs].reverse().slice(-30);
  const maxDuration = Math.max(...displayRuns.map((r) => Math.max(r.duration_ms, 0)), 1000);

  return (
    <div className="rounded-lg border border-border bg-card p-4">
      <div className="mb-2 flex items-center justify-between text-xs text-muted">
        <span className="font-medium text-foreground">Duration history (last 30 runs)</span>
        {displayRuns.length > 0 ? <span>Max: {span(maxDuration)}</span> : <span>0 runs</span>}
      </div>
      {displayRuns.length === 0 ? (
        <div className="flex h-20 items-center justify-center text-xs text-muted">
          No runs recorded yet.
        </div>
      ) : (
        <>
          <TooltipProvider>
            <div className="flex h-24 items-end gap-1.5 overflow-x-auto pt-2 pb-1">
              {displayRuns.map((r) => {
                const ms = Math.max(r.duration_ms, 0);
                const heightPct = Math.max(8, Math.round((ms / maxDuration) * 100));
                const colorClass = pipelineRunColor(r.state);
                const isSelected = selectedRunId === r.id;
                const tip = `${r.state} · ${ms > 0 ? span(ms) : "0s"} · ${when(r.started_ms)}`;

                return (
                  <Tooltip key={r.id} label={tip}>
                    <button
                      type="button"
                      aria-label={`Run ${r.id}: ${r.state}, ${span(ms)}`}
                      onClick={() => onSelectRun?.(r)}
                      style={{ height: `${heightPct}%` }}
                      className={`w-4 min-w-3 shrink-0 rounded-t transition-all ${colorClass} ${
                        isSelected ? "ring-2 ring-primary ring-offset-1" : ""
                      }`}
                    />
                  </Tooltip>
                );
              })}
            </div>
          </TooltipProvider>
          <div className="mt-2 flex items-center justify-between text-2xs text-muted">
            <span>Oldest</span>
            <span>{displayRuns.length} runs</span>
            <span>Newest</span>
          </div>
        </>
      )}
    </div>
  );
}

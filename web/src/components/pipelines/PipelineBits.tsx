import { Play, Pause, AlertCircle, CheckCircle2, Clock, Ban } from "lucide-react";
import { Badge, Tooltip, TooltipProvider } from "@/design";
import type { PipelineRunState, PipelineStepState, PipelineLastRun } from "@/api";
import { cronToEnglish } from "@/cron";
import { span } from "@/components/RunBits";
import { when } from "@/format";
import { go } from "@/route";

export function pipelineRunColor(state: PipelineRunState | PipelineStepState): string {
  switch (state) {
    case "success":
      return "bg-emerald-500 hover:bg-emerald-600";
    case "failed":
    case "upstream_failed":
      return "bg-rose-500 hover:bg-rose-600";
    case "running":
      return "bg-sky-500 hover:bg-sky-600 animate-pulse";
    case "queued":
      return "bg-amber-500 hover:bg-amber-600";
    case "skipped":
    case "none":
    default:
      return "bg-zinc-400 hover:bg-zinc-500";
  }
}

export function pipelineDotColor(state: PipelineRunState | PipelineStepState): string {
  switch (state) {
    case "success":
      return "bg-emerald-500";
    case "failed":
    case "upstream_failed":
      return "bg-rose-500";
    case "running":
      return "bg-sky-500 animate-pulse";
    case "queued":
      return "bg-amber-500";
    case "skipped":
    case "none":
    default:
      return "bg-zinc-400";
  }
}

export function PipelineStatusBadge({ state }: { state: PipelineRunState | PipelineStepState }) {
  switch (state) {
    case "success":
      return (
        <Badge tone="success" className="inline-flex items-center gap-1 font-medium">
          <CheckCircle2 className="size-3" /> Success
        </Badge>
      );
    case "failed":
      return (
        <Badge tone="danger" className="inline-flex items-center gap-1 font-medium">
          <AlertCircle className="size-3" /> Failed
        </Badge>
      );
    case "upstream_failed":
      return (
        <Badge tone="danger" className="inline-flex items-center gap-1 font-medium">
          <AlertCircle className="size-3" /> Upstream failed
        </Badge>
      );
    case "running":
      return (
        <Badge tone="accent" className="inline-flex items-center gap-1 font-medium">
          <Clock className="size-3 animate-spin" /> Running
        </Badge>
      );
    case "queued":
      return (
        <Badge tone="warning" className="inline-flex items-center gap-1 font-medium">
          <Clock className="size-3" /> Queued
        </Badge>
      );
    case "skipped":
      return (
        <Badge tone="neutral" className="inline-flex items-center gap-1 font-medium">
          <Ban className="size-3" /> Skipped
        </Badge>
      );
    case "none":
    default:
      return (
        <Badge tone="neutral" className="inline-flex items-center gap-1 font-medium">
          None
        </Badge>
      );
  }
}

export function PipelinePauseBadge({ paused }: { paused: boolean }) {
  if (paused) {
    return (
      <Badge tone="warning" className="inline-flex items-center gap-1 font-medium">
        <Pause className="size-3" /> Paused
      </Badge>
    );
  }
  return (
    <Badge tone="success" className="inline-flex items-center gap-1 font-medium">
      <Play className="size-3" /> Active
    </Badge>
  );
}

export function PipelineStatusDots({
  pipelineId,
  ws,
  lastRuns,
}: {
  pipelineId: string;
  ws: string;
  lastRuns: { id: string; state: PipelineRunState; started_ms: number; duration_ms: number }[];
}) {
  if (!lastRuns || lastRuns.length === 0) {
    return <span className="text-xs text-muted">—</span>;
  }
  // Up to 5 most recent runs, chronological left-to-right (oldest to newest)
  const recent = [...lastRuns].slice(0, 5).reverse();

  return (
    <TooltipProvider>
      <div className="flex items-center gap-1.5 py-1">
        {recent.map((r) => {
          const tip = `${r.state} · ${when(r.started_ms)}${r.duration_ms >= 0 ? ` · ${span(r.duration_ms)}` : ""}`;
          return (
            <Tooltip key={r.id} label={tip}>
              <button
                type="button"
                aria-label={`Run ${r.id}: ${r.state}`}
                onClick={(e) => {
                  e.stopPropagation();
                  go({ screen: "pipeline", ws, id: pipelineId });
                }}
                className={`size-2.5 rounded-full transition-transform hover:scale-125 focus:outline-none ${pipelineDotColor(
                  r.state,
                )}`}
              />
            </Tooltip>
          );
        })}
      </div>
    </TooltipProvider>
  );
}

export function pipelineScheduleToEnglish(schedule: string | null | undefined, paused?: boolean): string {
  if (!schedule) return "Manual only";
  const desc = cronToEnglish(schedule);
  if (paused) return `${desc} (paused)`;
  return desc;
}

export function nextRunToEnglish(next_run_ms: number | null | undefined, paused?: boolean): string {
  if (paused || !next_run_ms) return "—";
  const diff = next_run_ms - Date.now();
  if (diff <= 0) return "Due now";
  const minutes = Math.round(diff / 60000);
  if (minutes < 60) return `in ${minutes}m`;
  const hours = Math.round(minutes / 60);
  if (hours < 24) return `in ${hours}h`;
  const days = Math.round(hours / 24);
  return `in ${days}d`;
}

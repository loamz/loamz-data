import { cn } from "@/design";
import { stateLabel, type ComputeState } from "@/computeState";

/** A compute's state as a mark: green when running, grey when offline. */
export function StateDot({ state, className }: { state: ComputeState; className?: string }) {
  return <span role="img" aria-label={stateLabel[state]} title={stateLabel[state]} className={cn("inline-block size-2.5 shrink-0 rounded-full", state === "running" ? "bg-success" : "bg-muted/50", className)} />;
}

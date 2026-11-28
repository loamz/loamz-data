import { Loader2 } from "lucide-react";
import type { ServingEndpoint } from "@/api";
import { cn } from "@/design";

export type ServingState = ServingEndpoint["state"];

export const stateLabel: Record<ServingState, string> = { stopped: "Stopped", starting: "Starting", ready: "Ready", failed: "Failed" };

/** What each state means, said plainly: a started endpoint stays "starting" until a runner reports its model is serving. */
export const stateNote: Record<ServingState, string> = {
  stopped: "Nothing is running. Start it, or send a request from Try it, which wakes it.",
  starting: "Waiting for a runner to load the model. It becomes ready only when the runner reports the model is serving.",
  ready: "The model is serving requests.",
  failed: "The run ended before the endpoint was stopped.",
};

/** The state as a mark: green when ready, a spinner while starting, red when failed, grey when stopped. */
export function StateDot({ state, className }: { state: ServingState; className?: string }) {
  if (state === "starting") return <Loader2 className={cn("icon-free size-3.5 shrink-0 animate-spin text-accent", className)} role="img" aria-label={stateLabel[state]} />;
  return <span role="img" aria-label={stateLabel[state]} title={stateLabel[state]} className={cn("inline-block size-2.5 shrink-0 rounded-full", state === "ready" ? "bg-success" : state === "failed" ? "bg-danger" : "bg-muted/50", className)} />;
}

export const latency = (ms: number | null): string => (ms === null ? "—" : ms >= 10_000 ? `${(ms / 1000).toFixed(0)} s` : ms >= 1000 ? `${(ms / 1000).toFixed(1)} s` : `${ms} ms`);

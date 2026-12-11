import type { Compute } from "@/api";

export type ComputeState = "running" | "offline";

/** What a person sees of a piece of compute: a machine is running while its agent answers. */
export function computeState(c: Pick<Compute, "online">): ComputeState {
  return c.online ? "running" : "offline";
}

export const stateLabel: Record<ComputeState, string> = { running: "Running", offline: "Offline" };

export const sizeLabel = (c: Pick<Compute, "max_memory_mb" | "max_cpu_millis">): string => {
  const cpu = c.max_cpu_millis / 1000;
  const gb = c.max_memory_mb / 1024;
  return `${cpu === 1 ? "1 CPU" : `${cpu} CPUs`} · ${Number.isInteger(gb) ? gb : gb.toFixed(1)} GB`;
};

// What the Loamz Data API answers, and the plain-words helpers around it. No `vscode` import: this file is tested on its own.

export type Kind = "catalog" | "schema" | "table" | "volume" | "view" | "experiment" | "model" | "prompt" | "function";

export interface Securable {
  id: string;
  kind: Kind;
  parent_id: string;
  name: string;
  description?: string | null;
  owner?: string;
  created_ms?: number;
}

export interface SearchHit extends Securable {
  /** `catalog.schema.name` */
  path: string;
}

export interface Compute {
  id: string;
  name: string;
  /** `agent`: a machine that connects out. `serverless`: started when work arrives. */
  kind: "agent" | "serverless";
  online: boolean;
  max_memory_mb: number;
  max_cpu_millis: number;
  last_seen_ms: number;
  last_used_ms: number;
  starting: boolean;
  stopped_ms: number;
}

export type RunState = "queued" | "running" | "succeeded" | "failed" | "cancelled" | "timed_out";

export interface ResultSet {
  columns: { name: string; type: string }[];
  rows: unknown[][];
  truncated: boolean;
}

export interface Run {
  id: string;
  kind: "sql" | "job";
  state: RunState;
  title: string;
  requested_by?: string;
  target_id?: string;
  created_ms: number;
  started_ms?: number;
  finished_ms?: number;
  error?: string;
  exit_code?: number;
  cancelling?: boolean;
  queued_ms?: number;
  run_ms?: number;
  result_access?: "available" | "restricted";
  stdout?: string;
  stderr?: string;
  result?: ResultSet | null;
}

export interface TableColumn {
  name: string;
  type: string;
}

export const isRunning = (r: Pick<Run, "state">): boolean => r.state === "queued" || r.state === "running";

/** How long a serverless warehouse stays up after its last statement. */
export const IDLE_STOP_MS = 60_000;

export type ComputeState = "running" | "starting" | "stopped" | "offline";

/** A machine is running when its agent answers; a serverless warehouse is running for a minute after its last statement, else stopped. */
export function computeState(c: Pick<Compute, "kind" | "online" | "last_used_ms" | "stopped_ms" | "starting">, now: number): ComputeState {
  if (c.kind === "serverless" && c.starting) return "starting";
  if (c.kind === "serverless") return c.last_used_ms > 0 && c.stopped_ms < c.last_used_ms && now - c.last_used_ms < IDLE_STOP_MS ? "running" : "stopped";
  return c.online ? "running" : "offline";
}

export const stateLabel: Record<ComputeState, string> = { running: "Running", starting: "Starting", stopped: "Stopped", offline: "Offline" };

export function sizeLabel(c: Pick<Compute, "max_memory_mb" | "max_cpu_millis">): string {
  const cpu = c.max_cpu_millis / 1000;
  const gb = c.max_memory_mb / 1024;
  return `${cpu === 1 ? "1 CPU" : `${cpu} CPUs`} · ${Number.isInteger(gb) ? gb : gb.toFixed(1)} GB`;
}

/** What a piece of compute can run, in plain words. */
export function runsLabel(c: Pick<Compute, "kind">): string {
  return c.kind === "serverless" ? "SQL only (serverless)" : "SQL and jobs";
}

/** Whether a statement can start on it now (a stopped serverless warehouse is started by the person first). */
export const canRunNow = (state: ComputeState): boolean => state === "running";

export function ageText(ms: number, now: number): string {
  const s = Math.round((now - ms) / 1000);
  if (s < 45) return "just now";
  if (s < 3600) return `${Math.round(s / 60)} min ago`;
  if (s < 86400) return `${Math.round(s / 3600)} h ago`;
  return `${Math.round(s / 86400)} d ago`;
}

/** The codicon and theme colour that stand for a run's state. */
export function runIcon(state: RunState): { icon: string; color: string } {
  switch (state) {
    case "succeeded":
      return { icon: "pass", color: "testing.iconPassed" };
    case "failed":
    case "timed_out":
      return { icon: "error", color: "testing.iconFailed" };
    case "cancelled":
      return { icon: "circle-slash", color: "disabledForeground" };
    case "running":
      return { icon: "sync~spin", color: "charts.blue" };
    default:
      return { icon: "clock", color: "charts.yellow" };
  }
}

export const stateWords: Record<RunState, string> = {
  queued: "Queued",
  running: "Running",
  succeeded: "Succeeded",
  failed: "Failed",
  cancelled: "Cancelled",
  timed_out: "Timed out",
};

/** `catalog.schema.table` from the parts, each as it was named. */
export const fullName = (parts: string[]): string => parts.join(".");

/** A cell of a result as text: nothing for null, JSON for objects. */
export function cellText(v: unknown): string {
  if (v === null || v === undefined) return "";
  return typeof v === "object" ? JSON.stringify(v) : String(v);
}

/** The words that say why a run did not succeed, or undefined when it did. */
export function failureText(r: Pick<Run, "state" | "error" | "stderr">): string | undefined {
  if (r.state === "succeeded" || r.state === "queued" || r.state === "running") return undefined;
  if (r.state === "cancelled") return "The run was cancelled.";
  if (r.state === "timed_out") return r.error || "The run took longer than its time limit.";
  return r.error || lastLines(r.stderr ?? "", 3) || "The run failed.";
}

/** A duration in plain units. */
export function span(ms: number): string {
  if (ms < 1000) return `${Math.max(0, Math.round(ms))} ms`;
  if (ms < 60_000) return `${(ms / 1000).toFixed(1)} s`;
  const m = Math.floor(ms / 60_000);
  return `${m} min ${Math.round((ms % 60_000) / 1000)} s`;
}

const SAFE_NAME = /^[A-Za-z_][A-Za-z0-9_$]*$/;

/** A dotted name for SQL: each part as it is when it is a plain name, else in double quotes. */
export function quoteName(parts: string[]): string {
  return parts.map((p) => (SAFE_NAME.test(p) ? p : `"${p.replace(/"/g, '""')}"`)).join(".");
}

/** What the "Show Output" document says about a run: how it went, what it printed, and why it failed. */
export function formatRunOutput(r: Run): string {
  const lines = [`${r.title}`, `State: ${stateWords[r.state]}${r.run_ms !== undefined && r.run_ms >= 0 ? ` · ran ${span(r.run_ms)}` : ""}`, `Run: ${r.id}`, ""];
  const why = failureText(r);
  if (why) lines.push("Why it failed", why, "");
  if (r.stdout?.trim()) lines.push("Output", r.stdout.trimEnd(), "");
  if (r.stderr?.trim()) lines.push("Errors", r.stderr.trimEnd(), "");
  if (r.result) lines.push(`Result: ${r.result.rows.length} row${r.result.rows.length === 1 ? "" : "s"}${r.result.truncated ? " (stopped at the row limit)" : ""}`, r.result.columns.map((c) => c.name).join("\t"), ...r.result.rows.slice(0, 50).map((row) => row.map(cellText).join("\t")), "");
  if (r.result_access === "restricted") lines.push("Output is unavailable because access to the input data could not be verified.", "");
  return `${lines.join("\n").trimEnd()}\n`;
}

function lastLines(text: string, n: number): string {
  return text
    .split("\n")
    .map((l) => l.trimEnd())
    .filter((l) => l.trim())
    .slice(-n)
    .join("\n");
}

/** What the status bar says about the person's git sign-ins: who, on which host, or how to add one. */
export function gitStatus(items: { host: string; username: string }[]): { text: string; tooltip: string } {
  const first = items[0];
  if (!first) return { text: "$(github) Git: not connected", tooltip: "No git token saved. Click to add one in the console, then git clone and push work without a password." };
  const more = items.length > 1 ? ` +${items.length - 1}` : "";
  return { text: `$(github) ${first.username}${more}`, tooltip: items.map((i) => `${i.username} on ${i.host}`).join("\n") + "\nGit uses these through Loamz; change them in the console." };
}

export type KernelState = "starting" | "idle" | "busy" | "stopped";

export interface Kernel {
  id: string;
  workspace_id?: string;
  compute: string;
  compute_name?: string;
  state: KernelState;
  created_at_ms?: number;
  last_activity_ms?: number;
  environment?: string;
}

export const kernelStateLabel: Record<KernelState, string> = {
  starting: "Starting…",
  idle: "Idle",
  busy: "Busy",
  stopped: "Stopped",
};

export const kernelStateIcon: Record<KernelState, string> = {
  starting: "sync~spin",
  idle: "notebook",
  busy: "loading~spin",
  stopped: "debug-stop",
};

export function kernelStatus(kernel: Kernel | undefined, computeName?: string, now = Date.now()): { text: string; tooltip: string } {
  if (!kernel) {
    return {
      text: "$(notebook) Kernel: none",
      tooltip: computeName
        ? `No kernel running on ${computeName}. Click for actions to start one.`
        : "No kernel running. Click to start a kernel or attach compute.",
    };
  }
  const name = kernel.compute_name ?? computeName ?? kernel.compute;
  const label = kernelStateLabel[kernel.state] ?? kernel.state;
  const icon = kernelStateIcon[kernel.state] ?? "notebook";
  const idleMs = kernel.last_activity_ms ? Math.max(0, now - kernel.last_activity_ms) : undefined;
  const idlePart = idleMs !== undefined && kernel.state === "idle" ? ` · idle ${span(idleMs)}` : "";
  return {
    text: `$(${icon}) Kernel: ${kernel.state} (${name})`,
    tooltip: `Kernel ${kernel.id}\nCompute: ${name}\nState: ${label}${idlePart}\nClick for quick actions (restart, interrupt, switch compute).`,
  };
}

// The pure part of the Workflows screens: where each step is drawn, what a step says about itself, and small edits to a definition.
import type { Definition, Expr, RunStatus, Step, StepKind } from "@/workflows";

/** Steps in columns: a step sits one column right of the deepest step it needs, and in the order of the definition within a column. */
export function layout(steps: Step[]): { columns: string[][]; depth: Map<string, number> } {
  const byId = new Map(steps.map((s) => [s.id, s]));
  const depth = new Map<string, number>();
  const of = (id: string, seen: Set<string>): number => {
    const known = depth.get(id);
    if (known !== undefined) return known;
    const step = byId.get(id);
    if (!step || seen.has(id)) return 0;
    seen.add(id);
    const d = step.needs.length ? 1 + Math.max(...step.needs.map((n) => of(n, new Set(seen)))) : 0;
    depth.set(id, d);
    return d;
  };
  for (const s of steps) of(s.id, new Set());
  const columns: string[][] = [];
  for (const s of steps) (columns[depth.get(s.id) ?? 0] ??= []).push(s.id);
  return { columns: columns.map((c) => c ?? []), depth };
}

const op = (name: string) => ({ eq: "=", ne: "≠", gt: ">", gte: "≥", lt: "<", lte: "≤", in: "in", contains: "contains", and: "and", or: "or" })[name] ?? name;
/** An expression as a short line: `steps.check.result.ok = true`. */
export function say(e: Expr | undefined): string {
  if (e === undefined || e === null) return "";
  if (typeof e !== "object") return typeof e === "string" ? `“${e}”` : String(e);
  if ("ref" in e) return e.ref;
  const [a, b] = e.args;
  if (e.args.length === 2 && ["eq", "ne", "gt", "gte", "lt", "lte", "in", "contains"].includes(e.op)) return `${say(a)} ${op(e.op)} ${say(b)}`;
  if (e.op === "not" || e.op === "exists") return `${e.op} ${say(a)}`;
  return e.args.map(say).join(` ${op(e.op)} `);
}

export function summary(s: Step, agents: Record<string, string> = {}): string {
  switch (s.kind) {
    case "agent":
      return `${agents[s.agent ?? ""] ?? (s.agent || "no agent")}${s.prompt ? `: ${s.prompt}` : ""}`;
    case "pipeline":
      return agents[s.pipeline ?? ""] ?? (s.pipeline ? "a Data pipeline" : "no pipeline");
    case "approval":
      // A count, not the ids: the names are in the step's panel and in the run view.
      return s.approvers?.length ? `${s.approvers.length} ${s.approvers.length === 1 ? "approver" : "approvers"}` : "no approver";
    case "branch":
      return say(s.when) || "no condition";
    case "wait":
      return waitText(s.seconds ?? 0);
    case "set":
      return say(s.value) || "no value";
  }
}

export function waitText(seconds: number): string {
  if (seconds >= 86400 && seconds % 86400 === 0) return `${seconds / 86400} d`;
  if (seconds >= 3600 && seconds % 3600 === 0) return `${seconds / 3600} h`;
  if (seconds >= 60 && seconds % 60 === 0) return `${seconds / 60} min`;
  return `${seconds} s`;
}

/** A step id that is free: `agent`, `agent-2`, … (lowercase, digits, - and _; the server's rule). */
export function freshId(steps: Step[], kind: StepKind): string {
  const taken = new Set(steps.map((s) => s.id));
  if (!taken.has(kind)) return kind;
  for (let i = 2; ; i++) if (!taken.has(`${kind}-${i}`)) return `${kind}-${i}`;
}

export function newStep(steps: Step[], kind: StepKind, after: string | null, agent = ""): Step {
  const base: Step = { id: freshId(steps, kind), kind, needs: after ? [after] : [] };
  if (kind === "agent") return { ...base, agent, prompt: "" };
  if (kind === "approval") return { ...base, approvers: [] };
  // A pipeline takes longer than the usual five minutes: an hour unless the person says otherwise.
  if (kind === "pipeline") return { ...base, pipeline: "", params: {}, timeout_s: 3600 };
  if (kind === "wait") return { ...base, seconds: 60 };
  if (kind === "branch") return { ...base, when: { op: "eq", args: [{ ref: "params.x" }, true] }, then: [], otherwise: [] };
  return { ...base, value: "" };
}

/** Takes a step out, and every mention of it (`needs`, `then`, `otherwise`); what needed it now needs what it needed. */
export function removeStep(d: Definition, id: string): Definition {
  const gone = d.steps.find((s) => s.id === id);
  const inherits = gone?.needs ?? [];
  const steps = d.steps
    .filter((s) => s.id !== id)
    .map((s) => {
      const needs = s.needs.includes(id) ? [...new Set([...s.needs.filter((n) => n !== id), ...inherits])] : s.needs;
      return { ...s, needs, ...(s.then ? { then: s.then.filter((t) => t !== id) } : {}), ...(s.otherwise ? { otherwise: s.otherwise.filter((t) => t !== id) } : {}) };
    });
  return { ...d, steps };
}

/** Renames a step and every mention of it, including `steps.<id>.…` references inside conditions and values. */
export function renameStep(d: Definition, from: string, to: string): Definition {
  const swap = (id: string) => (id === from ? to : id);
  const fix = (e: Expr | undefined): Expr | undefined => {
    if (e === undefined || e === null || typeof e !== "object") return e;
    if ("ref" in e) return { ref: e.ref.startsWith(`steps.${from}.`) || e.ref === `steps.${from}` ? e.ref.replace(`steps.${from}`, `steps.${to}`) : e.ref };
    return { op: e.op, args: e.args.map((a) => fix(a) as Expr) };
  };
  return {
    ...d,
    steps: d.steps.map((s) => {
      const out: Step = { ...s, id: swap(s.id), needs: s.needs.map(swap) };
      if (s.then) out.then = s.then.map(swap);
      if (s.otherwise) out.otherwise = s.otherwise.map(swap);
      if (s.when !== undefined) out.when = fix(s.when) as Expr;
      if (s.value !== undefined) out.value = fix(s.value) as Expr;
      return out;
    }),
  };
}

/** Would `from → to` close a loop? (`to` already leads to `from`.) */
export function wouldLoop(steps: Step[], from: string, to: string): boolean {
  const needs = new Map(steps.map((s) => [s.id, s.needs]));
  const seen = new Set<string>();
  const walk = (id: string): boolean => {
    if (id === to) return true;
    if (seen.has(id)) return false;
    seen.add(id);
    return (needs.get(id) ?? []).some(walk);
  };
  return from === to || walk(from);
}

/** The first thing wrong with a definition that the server would refuse, so Save can say it before asking. Empty when nothing is. */
export function problems(d: Definition): string[] {
  const out: string[] = [];
  if (!d.steps.length) out.push("Add a first step.");
  const ids = new Set<string>();
  for (const s of d.steps) {
    if (!/^[a-z][a-z0-9_-]{0,39}$/.test(s.id)) out.push(`Step “${s.id}”: use lowercase letters, digits, - and _, starting with a letter.`);
    if (ids.has(s.id)) out.push(`Two steps are called “${s.id}”.`);
    ids.add(s.id);
    if (s.kind === "agent" && !s.agent) out.push(`Step ${s.id}: choose an agent.`);
    if (s.kind === "pipeline" && !s.pipeline) out.push(`Step ${s.id}: choose a pipeline.`);
    if (s.kind === "approval" && !s.approvers?.length) out.push(`Step ${s.id}: name who may approve.`);
    if (s.kind === "branch" && !(s.then?.length || s.otherwise?.length)) out.push(`Step ${s.id}: say which steps it chooses between.`);
  }
  return out;
}

export const runTone: Record<RunStatus, "success" | "danger" | "accent" | "warning" | "neutral"> = { succeeded: "success", failed: "danger", running: "accent", waiting: "accent", needs_owner: "warning", cancelled: "neutral", unknown: "neutral" };
export const runLabel: Record<RunStatus, string> = { succeeded: "Succeeded", failed: "Failed", running: "Running", waiting: "Waiting for approval", needs_owner: "Paused: needs you", cancelled: "Cancelled", unknown: "Unknown" };
/** What started a run, in words (the server sends `manual`, `schedule`, …). */
export const causeLabel = (cause: string) => (cause === "manual" || cause === "" ? "Run by hand" : cause.charAt(0).toUpperCase() + cause.slice(1).replace(/[-_]/g, " "));
export const isLive = (s: RunStatus) => s === "running" || s === "waiting" || s === "needs_owner";

export const statusText = { draft: "Draft", published: "Published", paused: "Paused", retired: "Retired" } as const;

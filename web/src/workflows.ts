// Workflows as Loamz Agents' public API shows them (`/api/v1/workflows`). The browser calls it with the person's own token, as it does for agents.

import { agentsFetch } from "./agents";

export type StepKind = "agent" | "pipeline" | "approval" | "branch" | "wait" | "set";
export const STEP_KINDS: { kind: StepKind; label: string; blurb: string }[] = [
  { kind: "agent", label: "Agent", blurb: "An agent does something and answers" },
  { kind: "pipeline", label: "Pipeline", blurb: "Runs a Data pipeline and waits for it" },
  { kind: "approval", label: "Approval", blurb: "Waits until a person says yes or no" },
  { kind: "branch", label: "Branch", blurb: "Goes one way or the other by a condition" },
  { kind: "wait", label: "Wait", blurb: "Pauses for a while" },
  { kind: "set", label: "Set value", blurb: "Names a value for later steps" },
];

export type RunIf = "all_success" | "all_done" | "any_failed";
/** A condition or a value: a literal, `{ref}` into `params.…` or `steps.<id>.result.…`, or `{op, args}`. */
export type Expr = string | number | boolean | null | { ref: string } | { op: string; args: Expr[] };

export type Step = {
  id: string;
  kind: StepKind;
  needs: string[];
  run_if?: RunIf;
  retry?: { max: number; backoff_s: number };
  timeout_s?: number;
  agent?: string;
  prompt?: string;
  /** The Data pipeline's id, and the values it runs with (text may hold {{params.x}} or {{steps.id.result.y}}). */
  pipeline?: string;
  params?: Record<string, string | number | boolean | null>;
  approvers?: string[];
  seconds?: number;
  when?: Expr;
  then?: string[];
  otherwise?: string[];
  value?: Expr;
};
export type Definition = { name: string; params: Record<string, string | number | boolean | null>; steps: Step[] };

export type WorkflowStatus = "draft" | "published" | "paused" | "retired";
export type Workflow = {
  id: string;
  name: string;
  data_workspace: string | null;
  status: WorkflowStatus;
  published_version: number;
  has_principal: boolean;
  draft: Definition;
  created_at: number;
  updated_at: number;
};
export type Version = { version: number; definition: Definition; published_by: string; published_at: number };
/** `needs_owner`: the server restarted and a run on your own sign-in waits for you to resume it. */
export type RunStatus = "running" | "waiting" | "needs_owner" | "succeeded" | "failed" | "cancelled" | "unknown";
export type RunItem = { run_id: string; workflow_id: string; version: number; status: RunStatus; cause: string; started_at: number };
export type Approval = { run_id: string; workflow_id: string; workflow_name: string; step: string; approvers: string[]; requested_at: number };
export type StepOutcome = { status: "succeeded" | "failed" | "skipped" | "rejected"; result?: unknown; error?: string };
export type RunDetail = RunItem & { steps: Record<string, StepOutcome>; pending: Approval[]; result: { status: string } | null };

const path = (id: string) => `/api/v1/workflows/${encodeURIComponent(id)}`;
const json = (body: unknown) => JSON.stringify(body);

export const listWorkflows = async (base: string, workspace: string) =>
  (await agentsFetch<{ items: Workflow[] }>(base, "/api/v1/workflows")).items.filter((w) => w.data_workspace === workspace);
export const getWorkflow = (base: string, id: string) => agentsFetch<Workflow>(base, path(id));
export const createWorkflow = (base: string, body: { name: string; data_workspace: string; definition: Definition }) =>
  agentsFetch<Workflow>(base, "/api/v1/workflows", { method: "POST", body: json(body) });
export const renameWorkflow = (base: string, id: string, name: string) => agentsFetch<Workflow>(base, path(id), { method: "PATCH", body: json({ name }) });
export const setStatus = (base: string, id: string, status: WorkflowStatus) => agentsFetch<Workflow>(base, path(id), { method: "PATCH", body: json({ status }) });
export const deleteWorkflow = (base: string, id: string) => agentsFetch<void>(base, path(id), { method: "DELETE" });
export const saveDraft = (base: string, id: string, definition: Definition) => agentsFetch<Workflow>(base, `${path(id)}/draft`, { method: "PUT", body: json({ definition }) });
export const validateDraft = (base: string, id: string) => agentsFetch<{ valid: boolean; errors: string[] }>(base, `${path(id)}/validate`, { method: "POST" });
export const publish = (base: string, id: string) => agentsFetch<Workflow>(base, `${path(id)}/publish`, { method: "POST" });
export const versions = async (base: string, id: string) => (await agentsFetch<{ items: Version[] }>(base, `${path(id)}/versions`)).items;
export const startRun = (base: string, id: string, body: { params: Record<string, unknown>; version?: number; draft?: boolean }) =>
  agentsFetch<RunItem>(base, `${path(id)}/runs`, { method: "POST", body: json(body) });
export const listRuns = async (base: string, id: string) => (await agentsFetch<{ items: RunItem[] }>(base, `${path(id)}/runs`)).items;
export const getRun = (base: string, run: string) => agentsFetch<RunDetail>(base, `/api/v1/workflow-runs/${encodeURIComponent(run)}`);
export const resumeRun = (base: string, run: string) => agentsFetch<void>(base, `/api/v1/workflow-runs/${encodeURIComponent(run)}/resume`, { method: "POST" });
export const cancelRun = (base: string, run: string) => agentsFetch<void>(base, `/api/v1/workflow-runs/${encodeURIComponent(run)}/cancel`, { method: "POST" });
export const approvals = async (base: string) => (await agentsFetch<{ items: Approval[] }>(base, "/api/v1/workflow-approvals")).items;
export const decide = (base: string, run: string, step: string, approved: boolean, comment: string) =>
  agentsFetch<void>(base, `/api/v1/workflow-runs/${encodeURIComponent(run)}/approvals/${encodeURIComponent(step)}`, { method: "POST", body: json({ approved, comment }) });

// Triggers are Loamz Agents' automations whose target is this workflow (`/api/v1/automations`).
export type When =
  | { kind: "schedule"; cron: string; interval_seconds?: number; timezone: string }
  | { kind: "webhook" }
  | { kind: "data_event"; events: DataEventKind[]; subject: string };
export type DataEventKind = "run.succeeded" | "run.failed" | "table.committed" | "file.arrived";
export type Trigger = {
  id: string;
  name: string;
  workflow_id: string;
  when: When;
  status: "active" | "paused";
  max_runs_per_day: number;
  last_error: string;
  next_run_at: number | null;
  last_fired_at: number | null;
  webhook_secret?: string | null;
  webhook_path?: string | null;
};
const trigger = (id: string) => `/api/v1/automations/${encodeURIComponent(id)}`;
export const listTriggers = async (base: string, workflow: string) =>
  (await agentsFetch<{ items: Trigger[] }>(base, "/api/v1/automations")).items.filter((t) => t.workflow_id === workflow);
export const createTrigger = (base: string, body: { name: string; workflow_id: string; when: When; principal_token: string; max_runs_per_day: number }) =>
  agentsFetch<Trigger>(base, "/api/v1/automations", { method: "POST", body: json(body) });
export const setTriggerStatus = (base: string, id: string, status: Trigger["status"]) => agentsFetch<Trigger>(base, trigger(id), { method: "PATCH", body: json({ status }) });
export const deleteTrigger = (base: string, id: string) => agentsFetch<void>(base, trigger(id), { method: "DELETE" });

// The Data API, one function per call. Errors are RFC 9457 problem documents; they become an `ApiError` carrying the
// server's own words, which are written to be shown to a person.

import { signOut, token } from "./auth";
import * as mockConnections from "./mocks/connections";
import {
  mock as isKernelMock,
  mockGetKernel,
  mockInterruptKernel,
  mockListKernels,
  mockRestartKernel,
  mockStartKernel,
  mockStopKernel,
  standardNotebookTemplate,
} from "./mocks/kernels";

export class ApiError extends Error {
  constructor(
    readonly status: number,
    message: string,
  ) {
    super(message);
  }
}

export type Kind = "catalog" | "schema" | "table" | "volume" | "view" | "experiment" | "model" | "prompt" | "function" | "pipeline";
export type Role = "reader" | "contributor" | "owner";

export interface OrgInfo {
  id: string;
  alias: string;
  kind: "org" | "personal";
  has_account: boolean;
  account_admin: boolean;
}
export interface WorkspaceInfo {
  id: string;
  name: string;
  org_id: string;
  org_alias: string;
  admin: boolean;
}
export interface Me {
  subject: string;
  name: string;
  email: string;
  kind: "person" | "service";
  groups: string[];
  agent: string | null;
  orgs: OrgInfo[];
  workspaces: WorkspaceInfo[];
  /** The installation's admin: creates organizations. */
  platform_admin: boolean;
}
/** Someone just added to an organization. The password is set only when they were made now: shown once, changed at first sign-in. */
export interface Invited {
  subject: string;
  email: string;
  temporary_password: string | null;
}
export interface Workspace {
  id: string;
  org_id: string;
  name: string;
  created_ms: number;
  admin: boolean;
  account_admin: boolean;
}
export interface Member {
  principal: string;
  role: "admin" | "user";
}
export interface Securable {
  id: string;
  kind: Kind;
  parent_id: string;
  name: string;
  description: string | null;
  tags: string[];
  owner: string;
  classification: string;
  placement: string;
  consistency: string;
  created_ms: number;
}
export interface SearchHit extends Securable {
  path: string;
}
export interface SearchFilters {
  q?: string;
  kind?: Kind;
  tag?: string;
  owner?: string;
  limit?: number;
}
export interface Held {
  principal: string;
  role: Role | null;
  privileges: string[];
}
export interface FileEntry {
  path: string;
  size: number;
}
export interface AuditEntry {
  seq: number;
  at_ms: number;
  actor: string;
  on_behalf_of: string;
  action: string;
  target: string;
  outcome: string;
}
export interface Task {
  id: string;
  kind: string;
  state: "pending" | "done" | "failed";
  attempts: number;
  last_error: string;
}
export interface Verdict {
  intact: boolean;
  entries: number;
  first_broken: number | null;
}

/** Reads an error answer into words. Anything that is not a problem document gets a plain sentence for its status. */
export async function readError(res: Response): Promise<ApiError> {
  try {
    const p = (await res.json()) as { detail?: unknown };
    if (typeof p.detail === "string" && p.detail) return new ApiError(res.status, p.detail);
  } catch {
    /* not JSON */
  }
  return new ApiError(res.status, res.status >= 500 ? "Something went wrong on our side." : `The request failed (${res.status}).`);
}

export async function send(method: string, path: string, body?: BodyInit | object, headers: Record<string, string> = {}): Promise<Response> {
  const t = await token();
  if (!t) {
    await signOut();
    throw new ApiError(401, "Sign in to continue.");
  }
  const isJson = body !== undefined && !(body instanceof Blob) && typeof body !== "string" && !(body instanceof ArrayBuffer);
  const res = await fetch(path, {
    method,
    headers: { Authorization: `Bearer ${t}`, ...(isJson ? { "Content-Type": "application/json" } : {}), ...headers },
    body: body === undefined ? undefined : isJson ? JSON.stringify(body) : (body as BodyInit),
  });
  if (res.status === 401) throw new ApiError(401, "Your session ended. Sign in again.");
  if (!res.ok) throw await readError(res);
  return res;
}

const json = async <T>(p: Promise<Response>): Promise<T> => (await p).json() as Promise<T>;
const seg = (path: string) => path.split("/").map(encodeURIComponent).join("/");
const enc = encodeURIComponent;
const none = (p: Promise<Response>) => p.then(() => undefined);

export const me = () => json<Me>(send("GET", "/api/v1/me"));

// Account console (an organization)
export const createOrganization = (alias: string, admin_email: string, admin_name: string) =>
  json<{ id: string; alias: string; admin: Invited }>(send("POST", "/api/v1/orgs", { alias, admin_email, admin_name }));
export const addPerson = (org: string, email: string, name: string) => json<Invited>(send("POST", `/api/v1/orgs/${enc(org)}/people`, { email, name }));
export const admins = async (org: string) => (await json<{ items: string[] }>(send("GET", `/api/v1/orgs/${enc(org)}/admins`))).items;
export const addAdmin = (org: string, principal: string) => none(send("PUT", `/api/v1/orgs/${enc(org)}/admins`, { principal }));
export const removeAdmin = (org: string, principal: string) => none(send("DELETE", `/api/v1/orgs/${enc(org)}/admins/${enc(principal)}`));
export const workspaces = async (org: string) => (await json<{ items: Workspace[] }>(send("GET", `/api/v1/orgs/${enc(org)}/workspaces`))).items;
export const createWorkspace = (org: string, name: string) => json<Workspace>(send("POST", `/api/v1/orgs/${enc(org)}/workspaces`, { name }));
export const audit = async (org: string, limit = 200) => (await json<{ items: AuditEntry[] }>(send("GET", `/api/v1/orgs/${enc(org)}/audit?limit=${limit}`))).items;
export const verify = (org: string) => json<Verdict>(send("GET", `/api/v1/orgs/${enc(org)}/audit/verify`));
export const erase = (org: string, subject: string) => json<{ task_id: string }>(send("POST", `/api/v1/orgs/${enc(org)}/erase`, { subject }));
export const task = (org: string, id: string) => json<Task>(send("GET", `/api/v1/orgs/${enc(org)}/tasks/${enc(id)}`));

// A workspace
const W = (ws: string) => `/api/v1/workspaces/${enc(ws)}`;
export function mlflowRequest(
  ws: string,
  method: "GET" | "POST" | "PUT" | "DELETE",
  path: string,
  query: Record<string, string> = {},
  body?: BodyInit | object,
): Promise<Response> {
  const search = new URLSearchParams(query).toString();
  return send(method, `${W(ws)}/mlflow/${path}${search ? `?${search}` : ""}`, body);
}
export interface ServicePrincipal {
  id: string;
  name: string;
  /** How grants and assignments name it: `sp:<id>`. */
  principal: string;
  created_by: string;
  created_ms: number;
}
export const servicePrincipals = async (ws: string) => (await json<{ items: ServicePrincipal[] }>(send("GET", `${W(ws)}/service-principals`))).items;
/** The token is in the answer once. */
export const createServicePrincipal = (ws: string, name: string) => json<ServicePrincipal & { token: string }>(send("POST", `${W(ws)}/service-principals`, { name }));
export const renewServicePrincipalToken = (ws: string, id: string) => json<{ token: string }>(send("POST", `${W(ws)}/service-principals/${enc(id)}/token`, {}));
export const deleteServicePrincipal = (ws: string, id: string) => none(send("DELETE", `${W(ws)}/service-principals/${enc(id)}`));
export interface StorageCredential {
  id: string;
  name: string;
  endpoint: string;
  region: string;
  provider: "rustfs";
  generation: number;
}
export interface StorageLocation {
  id: string;
  name: string;
  credential_id: string;
  bucket: string;
  prefix: string;
}
const S = (ws: string) => `/api/v1/workspaces/${enc(ws)}/storage`;
export const storageCredentials = async (ws: string) => (await json<{ items: StorageCredential[] }>(send("GET", `${S(ws)}/credentials`))).items;
export const createStorageCredential = (ws: string, body: { name: string; endpoint: string; region: string; provider: "rustfs"; secret: { kind: "sts"; access_key_id: string; secret_access_key: string } }) => json<StorageCredential>(send("POST", `${S(ws)}/credentials`, body));
export const deleteStorageCredential = (ws: string, id: string) => none(send("DELETE", `${S(ws)}/credentials/${enc(id)}`));
export const storageLocations = async (ws: string) => (await json<{ items: StorageLocation[] }>(send("GET", `${S(ws)}/locations`))).items;
export const createStorageLocation = (ws: string, body: Omit<StorageLocation, "id">) => json<StorageLocation>(send("POST", `${S(ws)}/locations`, body));
export const deleteStorageLocation = (ws: string, id: string) => none(send("DELETE", `${S(ws)}/locations/${enc(id)}`));
export type TableRules = { row_filter: string; masks: Record<string, string> };
export const tableRules = (ws: string, id: string) => json<TableRules>(send("GET", `${W(ws)}/securables/${enc(id)}/policy`));
export const setTableRules = (ws: string, id: string, rules: TableRules) => none(send("PUT", `${W(ws)}/securables/${enc(id)}/policy`, rules));
export const catalogCompute = async (ws: string, catalog: string) => (await json<{ compute: string[] }>(send("GET", `${W(ws)}/catalogs/${enc(catalog)}/compute`))).compute;
export const setCatalogCompute = (ws: string, catalog: string, compute: string[]) => none(send("PUT", `${W(ws)}/catalogs/${enc(catalog)}/compute`, { compute }));
export const workspace = (ws: string) => json<Workspace>(send("GET", W(ws)));
export const renameWorkspace = (ws: string, name: string) => json<Workspace>(send("PUT", W(ws), { name }));
export const deleteWorkspace = (ws: string) => none(send("DELETE", W(ws)));
export interface Shown {
  principal: string;
  name: string;
  email: string | null;
}
export const people = async (ws: string, ids: string[]) =>
  (await json<{ items: Shown[] }>(send("GET", `${W(ws)}/people?ids=${encodeURIComponent(ids.join(","))}`))).items;
export const members = async (ws: string) => (await json<{ items: Member[] }>(send("GET", `${W(ws)}/members`))).items;
export const assignMember = (ws: string, principal: string, role: "admin" | "user") => none(send("PUT", `${W(ws)}/members`, { principal, role }));
export const removeMember = (ws: string, principal: string) => none(send("DELETE", `${W(ws)}/members/${enc(principal)}`));
export const entitlements = (ws: string) => json<{ items: { principal: string; entitlement: string }[]; available: string[] }>(send("GET", `${W(ws)}/entitlements`));
export const entitle = (ws: string, principal: string, entitlement: string) => none(send("PUT", `${W(ws)}/entitlements`, { principal, entitlement }));
export const unentitle = (ws: string, principal: string, entitlement: string) => none(send("DELETE", `${W(ws)}/entitlements/${enc(principal)}/${enc(entitlement)}`));

// The catalog, in a workspace
export const list = async (ws: string, parent = "") => (await json<{ items: Securable[] }>(send("GET", `${W(ws)}/securables?parent_id=${enc(parent)}`))).items;
export const get = (ws: string, id: string) => json<Securable>(send("GET", `${W(ws)}/securables/${enc(id)}`));
export const search = async (ws: string, filters: SearchFilters = {}) => {
  const query = new URLSearchParams();
  for (const [key, value] of Object.entries(filters)) {
    if (value !== undefined && value !== "") query.set(key, String(value));
  }
  return (await json<{ items: SearchHit[] }>(send("GET", `${W(ws)}/search?${query}`))).items;
};
export const create = (ws: string, b: { kind: Kind; parent_id: string; name: string; classification?: string; consistency?: string; location?: string }) => json<Securable>(send("POST", `${W(ws)}/securables`, b));
export const drop = (ws: string, id: string) => json<{ task_id: string }>(send("DELETE", `${W(ws)}/securables/${enc(id)}`));
export const transfer = (ws: string, id: string, owner: string) => none(send("PUT", `${W(ws)}/securables/${enc(id)}/owner`, { owner }));
export const grants = async (ws: string, id: string) => (await json<{ items: Held[] }>(send("GET", `${W(ws)}/securables/${enc(id)}/grants`))).items;
export const assign = (ws: string, id: string, principal: string, role: Role) => none(send("PUT", `${W(ws)}/securables/${enc(id)}/grants`, { principal, role }));
export const revoke = (ws: string, id: string, principal: string) => none(send("DELETE", `${W(ws)}/securables/${enc(id)}/grants/${enc(principal)}`));

/** What holds files: a volume (any files) or a table (CSV or Parquet files a query reads as rows). */
export const files = async (ws: string, id: string) => (await json<{ items: FileEntry[] }>(send("GET", `${W(ws)}/volumes/${enc(id)}/files`))).items;
export const upload = (ws: string, id: string, path: string, file: Blob) => none(send("PUT", `${W(ws)}/volumes/${enc(id)}/files/${seg(path)}`, file, { "Content-Type": "application/octet-stream" }));
export const download = async (ws: string, id: string, path: string) => (await send("GET", `${W(ws)}/volumes/${enc(id)}/files/${seg(path)}`)).blob();
export const removeFile = (ws: string, id: string, path: string) => none(send("DELETE", `${W(ws)}/volumes/${enc(id)}/files/${seg(path)}`));

// Tables are Iceberg tables
export interface Column {
  name: string;
  type: string;
  required?: boolean;
}
export interface TableInfo {
  format: "iceberg";
  location: string;
  columns: { id: number; name: string; type: string | object; required: boolean }[];
  snapshots: { id: string; at_ms: number; operation?: string; records?: string; files?: string }[];
  current_snapshot: string;
  properties: Record<string, string>;
  /** About the whole table, from its current snapshot: no data read. */
  stats: { records: number | null; data_files: number | null; size_bytes: number | null; at_ms: number | null };
}
export const createTable = (ws: string, b: { parent_id: string; name: string; columns: Column[]; classification?: string }) => json<{ id: string }>(send("POST", `${W(ws)}/tables`, b));
export interface ColumnStat {
  id: number;
  name: string;
  values: number;
  nulls: number;
  min: string | null;
  max: string | null;
}
export interface TableStats {
  records: number;
  data_files: number;
  columns: ColumnStat[];
}
export const tableStats = (ws: string, id: string) => json<TableStats>(send("GET", `${W(ws)}/tables/${enc(id)}/stats`));
export const tableInfo = (ws: string, id: string) => json<TableInfo>(send("GET", `${W(ws)}/tables/${enc(id)}`));

// Compute
export interface Compute {
  id: string;
  name: string;
  /** `agent`: a machine that connects out. `serverless`: a provider's endpoint, started when work arrives. */
  kind: "agent" | "serverless";
  online: boolean;
  max_memory_mb: number;
  max_cpu_millis: number;
  last_seen_ms: number;
  /** When it last finished some work (0 for never): a serverless warehouse is running for a minute after this. */
  last_used_ms: number;
  /** Serverless compute that is starting up after someone started it. */
  starting: boolean;
  /** When a serverless warehouse was last stopped by hand (0 for never): it is stopped if that is after its last use. */
  stopped_ms: number;
  created_ms: number;
  /** Only in the answer to attaching it or giving it a new secret, and only once. */
  secret?: string;
}
export type RunState = "queued" | "running" | "succeeded" | "failed" | "cancelled" | "timed_out";
export interface Run {
  id: string;
  kind: "sql" | "job";
  state: RunState;
  title: string;
  requested_by: string;
  on_behalf_of: string;
  target_id: string;
  created_ms: number;
  started_ms: number;
  finished_ms: number;
  error: string;
  exit_code: number;
  cancelling: boolean;
  /** How long it waited before starting, and how long it ran once it had ended; -1 while not known yet. */
  queued_ms: number;
  run_ms: number;
  /** Whether the run was fired by the scheduler or started manually. */
  launched?: "scheduler" | "manual";
  /** The schedule that fired this run, or null/empty if started manually. */
  schedule_id?: string | null;
  /** Run details omit output when access to an input cannot be verified. */
  result_access?: "available" | "restricted";
  // Only on the one run, not in a list:
  spec?: { sql?: string; script?: string; tables?: { id: string; name: string }[]; inputs?: { id: string; kind: string; name: string }[]; output?: string; memory_mb?: number; cpu_millis?: number; timeout_s?: number };
  stdout?: string;
  stderr?: string;
  result?: { columns: { name: string; type: string }[]; rows: unknown[][]; truncated: boolean } | null;
}
export const isRunning = (r: Pick<Run, "state">) => r.state === "queued" || r.state === "running";

export const computeTargets = async (ws: string) => (await json<{ items: Compute[] }>(send("GET", `${W(ws)}/compute/targets`))).items;
export const runStatement = (ws: string, sql: string, limit: number, waitS = 30, target?: string) => json<Run>(send("POST", `${W(ws)}/sql/statements`, { sql, limit, wait_s: waitS, ...(target ? { target } : {}) }));
export interface SubmitJobRequest {
  title: string;
  script?: string;
  file?: { volume: string; path: string };
  inputs?: string[];
  reads?: string[];
  output?: string;
  target?: string;
  timeout_s?: number;
}
export const submitJob = (ws: string, b: SubmitJobRequest) => json<Run>(send("POST", `${W(ws)}/runs`, b));
export interface ImportFileRequest {
  target: string;
  volume?: string;
  path?: string;
  url?: string;
  mode?: "create" | "append" | "replace";
  format?: "csv" | "parquet";
  target_compute?: string;
}
export const importFile = (ws: string, b: ImportFileRequest) => json<Run>(send("POST", `${W(ws)}/imports`, b));
export interface RunFilter {
  kind?: "sql" | "job";
  /** A person's subject (an admin's narrowing). */
  by?: string;
  target?: string;
  state?: RunState;
  since_ms?: number;
  /** The `created_ms` of the oldest run of the page before. */
  before_ms?: number;
  limit?: number;
}
export const runs = async (ws: string, f: RunFilter = {}) => {
  const q = new URLSearchParams();
  for (const [k, v] of Object.entries(f)) if (v !== undefined && v !== "") q.set(k, String(v));
  return (await json<{ items: Run[] }>(send("GET", `${W(ws)}/runs?${q.toString()}`))).items;
};
export const run = (ws: string, id: string) => json<Run>(send("GET", `${W(ws)}/runs/${enc(id)}`));
export const cancelRun = (ws: string, id: string) => json<Run>(send("POST", `${W(ws)}/runs/${enc(id)}/cancel`, {}));

// Compute, in the account console
export interface Provider {
  id: "serverless" | "machine";
  name: string;
  description: string;
  available: boolean;
  max_memory_mb: number;
  max_cpu_millis: number;
  idle_stop_s: number;
}
export const providers = async (ws: string) => (await json<{ items: Provider[] }>(send("GET", `${W(ws)}/compute/providers`))).items;
export const attachCompute = (ws: string, b: { name: string; kind?: "agent" | "serverless"; endpoint?: string; max_memory_mb: number; max_cpu_millis: number }) => json<Compute>(send("POST", `${W(ws)}/compute/targets`, b));
export const newComputeSecret = (ws: string, id: string) => json<Compute>(send("POST", `${W(ws)}/compute/targets/${enc(id)}/secret`, {}));
export const startCompute = (ws: string, id: string) => none(send("POST", `${W(ws)}/compute/targets/${enc(id)}/start`, {}));
export const stopCompute = (ws: string, id: string) => none(send("POST", `${W(ws)}/compute/targets/${enc(id)}/stop`, {}));
export const detachCompute = (ws: string, id: string) => none(send("DELETE", `${W(ws)}/compute/targets/${enc(id)}`));

// Saved queries
export interface SavedQuery {
  id: string;
  owner: string;
  name: string;
  sql: string;
  /** The compute it last ran on; empty for none. */
  target_id: string;
  created_ms: number;
  updated_ms: number;
}
export interface QueryDraft {
  name: string;
  sql: string;
  target_id?: string;
}
export const savedQueries = async (ws: string) => (await json<{ items: SavedQuery[] }>(send("GET", `${W(ws)}/queries`))).items;
export const savedQuery = (ws: string, id: string) => json<SavedQuery>(send("GET", `${W(ws)}/queries/${enc(id)}`));
export const saveQuery = (ws: string, d: QueryDraft) => json<SavedQuery>(send("POST", `${W(ws)}/queries`, d));
export const changeQuery = (ws: string, id: string, d: QueryDraft) => json<SavedQuery>(send("PUT", `${W(ws)}/queries/${enc(id)}`, d));
export const deleteQuery = (ws: string, id: string) => none(send("DELETE", `${W(ws)}/queries/${enc(id)}`));

// Schedules & Job definitions
export type ScheduleState = "active" | "paused" | "deleted";
export type CadenceKind = "cron" | "interval";

export type ScheduleDefinition =
  | { kind: "sql"; sql: string }
  | { kind: "job"; script?: string; file?: { volume: string; path: string } }
  | { kind: "maintenance" }
  | { kind: "ingest"; ingest?: { volume: string; folder?: string; format: "csv" | "parquet"; target: string; max_files?: number }; volume?: string; folder?: string; format?: "csv" | "parquet"; target?: string; max_files?: number };

export interface Schedule {
  id: string;
  name: string;
  state: ScheduleState;
  cadence_kind: CadenceKind;
  cadence: string;
  next_run_ms: number;
  alerts_enabled: boolean;
  last_error: string;
  owner: string;
  definition?: ScheduleDefinition;
  created_ms: number;
  tags?: string[];
  description?: string;
}

export interface ScheduleAlert {
  id: string;
  run_id: string;
  state: string;
  created_ms: number;
  sent_ms: number;
  last_error: string;
}

export interface CreateScheduleRequest {
  name: string;
  cron?: string;
  interval_seconds?: number;
  sql?: string;
  job?: {
    title?: string;
    script?: string;
    file?: { volume: string; path: string };
    inputs?: string[];
    reads?: string[];
    output?: string;
    target?: string;
    timeout_s?: number;
  };
  ingest?: {
    volume: string;
    folder?: string;
    format: "csv" | "parquet";
    target: string;
    max_files?: number;
  };
  webhook_ref?: string;
}

export const schedules = async (ws: string) => (await json<{ items: Schedule[] }>(send("GET", `${W(ws)}/schedules`))).items;
export const schedule = async (ws: string, id: string) => {
  const all = await schedules(ws);
  const found = all.find((s) => s.id === id);
  if (!found) throw new Error("no such schedule");
  return found;
};
export const createSchedule = (ws: string, b: CreateScheduleRequest) => json<Schedule>(send("POST", `${W(ws)}/schedules`, b));
export const runSchedule = (ws: string, id: string) => json<{ task_id: string }>(send("POST", `${W(ws)}/schedules/${enc(id)}/run`, {}));
export const pauseSchedule = (ws: string, id: string) => none(send("PUT", `${W(ws)}/schedules/${enc(id)}/pause`, {}));
export const resumeSchedule = (ws: string, id: string) => none(send("PUT", `${W(ws)}/schedules/${enc(id)}/resume`, {}));
export const deleteSchedule = (ws: string, id: string) => none(send("DELETE", `${W(ws)}/schedules/${enc(id)}`));
export const scheduleAlerts = async (ws: string, id: string) => (await json<{ items: ScheduleAlert[] }>(send("GET", `${W(ws)}/schedules/${enc(id)}/alerts`))).items;

/** The caller's code editor in a workspace: opens or wakes it and sets the cookie that lets the page frame it. */
export interface EditorSession {
  state: "starting" | "running" | "failed";
  expires_ms: number;
  url: string;
}
export const openEditor = (ws: string) => json<EditorSession>(send("POST", `${W(ws)}/ide/session`, {}));

/** The reserved places of code in a workspace: the shared folder everyone works in, and the caller's own home. Made on first use. */
export interface CodePlace {
  id: string;
  name: string;
  path: string;
}
export interface CodePlaces {
  shared: CodePlace;
  home: CodePlace;
}
export const codePlaces = (ws: string) => json<CodePlaces>(send("PUT", `${W(ws)}/workspace-files`, {}));

export interface GitSignIn {
  host: string;
  username: string;
  created_ms: number;
}
export const gitSignIns = (ws: string) => json<{ items: GitSignIn[]; hosts: string[] }>(send("GET", `${W(ws)}/git-credentials`));
export const saveGitSignIn = (ws: string, host: string, username: string, token: string) =>
  send("PUT", `${W(ws)}/git-credentials/${enc(host)}`, { username, token }).then(() => undefined);
export const removeGitSignIn = (ws: string, host: string) => send("DELETE", `${W(ws)}/git-credentials/${enc(host)}`).then(() => undefined);

export interface RunSecret {
  name: string;
  created_ms: number;
}
export const runSecrets = async (ws: string) => (await json<{ items: RunSecret[] }>(send("GET", `${W(ws)}/run-secrets`))).items;
export const saveRunSecret = (ws: string, name: string, value: string) => send("PUT", `${W(ws)}/run-secrets/${enc(name)}`, { value }).then(() => undefined);
export const deleteRunSecret = (ws: string, name: string) => send("DELETE", `${W(ws)}/run-secrets/${enc(name)}`).then(() => undefined);

/** Opens the person's session for MLflow's own screens (a cookie for `/mlflow-ui/`), before they are framed. */
export const openMlflowUi = (ws: string) => json<{ ticket: string; expires_ms: number }>(send("POST", `${W(ws)}/mlflow-ui/session`, {}));
/** Ends the person's MLflow sessions here (signing out), so the next person at this browser finds nothing open. Never fails the sign-out. */
/** The same for Airflow's own screens (pipelines): a one-time ticket for its own address. */
export const openAirflowUi = (ws: string) => json<{ ticket: string; expires_ms: number }>(send("POST", `${W(ws)}/airflow-ui/session`, {}));
export const closeAirflowUi = (ws: string) => send("DELETE", `${W(ws)}/airflow-ui/session`).then(() => undefined, () => undefined);

export interface PipelineStep {
  id: string;
  kind: "sql" | "job" | "import";
  needs?: string[];
  retries?: number;
  sql?: string;
  file?: string;
  output?: string;
  target?: string;
  mode?: string;
}
export interface PipelineDefinition {
  description?: string;
  schedule?: string | null;
  steps: PipelineStep[];
}
export const getPipeline = (ws: string, id: string) => json<{ id: string; name: string; owner: string; definition: PipelineDefinition }>(send("GET", `${W(ws)}/pipelines/${enc(id)}`));
export const savePipeline = (ws: string, id: string, definition: PipelineDefinition) => json<{ id: string }>(send("PUT", `${W(ws)}/pipelines/${enc(id)}`, definition));
export const createPipeline = (ws: string, parent_id: string, name: string, definition: PipelineDefinition) =>
  json<Securable>(send("POST", `${W(ws)}/securables`, { kind: "pipeline", parent_id, name, definition }));

/** The same for Superset's own screens (dashboards). */
export const openSupersetUi = (ws: string) => json<{ ticket: string; expires_ms: number }>(send("POST", `${W(ws)}/superset-ui/session`, {}));
export const closeSupersetUi = (ws: string) => send("DELETE", `${W(ws)}/superset-ui/session`).then(() => undefined, () => undefined);

export const closeMlflowUi = (ws: string) => send("DELETE", `${W(ws)}/mlflow-ui/session`).then(() => undefined, () => undefined);

/** Brings MLflow's idea of what the person may do in step with the catalog's (only matters where MLflow has its own roles). Never fails the page. */
export const syncMlflowUi = (ws: string) => send("POST", `${W(ws)}/mlflow-ui/sync`, {}).then(() => undefined, () => undefined);

// Pipelines overview and operations (contract 0014 addendum)
export type {
  PipelineRunState,
  PipelineStepState,
  PipelineTrigger,
  PipelineLastRun,
  PipelineSummary,
  PipelineStepRun,
  PipelineRun,
  PipelineDetail,
} from "./mocks/pipelines";
import { isMockEnabled, mockStore, type PipelineSummary, type PipelineDetail, type PipelineRun } from "./mocks/pipelines";

export async function listPipelines(
  ws: string,
  params?: { q?: string; state?: string; limit?: number },
): Promise<PipelineSummary[]> {
  if (isMockEnabled()) {
    return mockStore.list(params?.q, params?.state, params?.limit);
  }
  const q = new URLSearchParams();
  if (params?.q) q.set("q", params.q);
  if (params?.state) q.set("state", params.state);
  if (params?.limit) q.set("limit", String(params.limit));
  const query = q.toString() ? `?${q.toString()}` : "";
  try {
    const res = await json<{ items: PipelineSummary[] }>(send("GET", `${W(ws)}/pipelines${query}`));
    return res.items;
  } catch (err: any) {
    if (err?.status === 404 || err?.status === 501 || err?.message?.includes("404")) {
      return mockStore.list(params?.q, params?.state, params?.limit);
    }
    throw err;
  }
}

export async function getPipelineDetail(ws: string, id: string): Promise<PipelineDetail> {
  if (isMockEnabled()) {
    const p = mockStore.get(id);
    if (!p) throw new ApiError(404, "Pipeline not found.");
    return p;
  }
  try {
    return await json<PipelineDetail>(send("GET", `${W(ws)}/pipelines/${enc(id)}`));
  } catch (err: any) {
    if (err?.status === 404 || err?.status === 501 || err?.message?.includes("404")) {
      const p = mockStore.get(id);
      if (p) return p;
    }
    throw err;
  }
}

export async function listPipelineRuns(
  ws: string,
  id: string,
  params?: { limit?: number; before_ms?: number },
): Promise<PipelineRun[]> {
  if (isMockEnabled()) {
    return mockStore.getRuns(id, params?.limit, params?.before_ms);
  }
  const q = new URLSearchParams();
  if (params?.limit) q.set("limit", String(params.limit));
  if (params?.before_ms) q.set("before_ms", String(params.before_ms));
  const query = q.toString() ? `?${q.toString()}` : "";
  try {
    const res = await json<{ items: PipelineRun[] }>(send("GET", `${W(ws)}/pipelines/${enc(id)}/runs${query}`));
    return res.items;
  } catch (err: any) {
    if (err?.status === 404 || err?.status === 501 || err?.message?.includes("404")) {
      return mockStore.getRuns(id, params?.limit, params?.before_ms);
    }
    throw err;
  }
}

export async function runPipeline(ws: string, id: string): Promise<{ id: string }> {
  if (isMockEnabled()) {
    return mockStore.run(id);
  }
  try {
    return await json<{ id: string }>(send("POST", `${W(ws)}/pipelines/${enc(id)}/runs`, {}));
  } catch (err: any) {
    if (err?.status === 404 || err?.status === 501 || err?.message?.includes("404")) {
      return mockStore.run(id);
    }
    throw err;
  }
}

export async function cancelPipelineRun(ws: string, id: string, runId: string): Promise<void> {
  if (isMockEnabled()) {
    mockStore.cancel(id, runId);
    return;
  }
  try {
    await send("POST", `${W(ws)}/pipelines/${enc(id)}/runs/${enc(runId)}/cancel`, {});
  } catch (err: any) {
    if (err?.status === 404 || err?.status === 501 || err?.message?.includes("404")) {
      mockStore.cancel(id, runId);
      return;
    }
    throw err;
  }
}

export async function retryPipelineStep(ws: string, id: string, runId: string, stepId: string): Promise<void> {
  if (isMockEnabled()) {
    mockStore.retryStep(id, runId, stepId);
    return;
  }
  try {
    await send("POST", `${W(ws)}/pipelines/${enc(id)}/runs/${enc(runId)}/steps/${enc(stepId)}/retry`, {});
  } catch (err: any) {
    if (err?.status === 404 || err?.status === 501 || err?.message?.includes("404")) {
      mockStore.retryStep(id, runId, stepId);
      return;
    }
    throw err;
  }
}

export async function pausePipeline(ws: string, id: string): Promise<void> {
  if (isMockEnabled()) {
    mockStore.pause(id);
    return;
  }
  try {
    await send("PUT", `${W(ws)}/pipelines/${enc(id)}/pause`, {});
  } catch (err: any) {
    if (err?.status === 404 || err?.status === 501 || err?.message?.includes("404")) {
      mockStore.pause(id);
      return;
    }
    throw err;
  }
}

export async function resumePipeline(ws: string, id: string): Promise<void> {
  if (isMockEnabled()) {
    mockStore.resume(id);
    return;
  }
  try {
    await send("PUT", `${W(ws)}/pipelines/${enc(id)}/resume`, {});
  } catch (err: any) {
    if (err?.status === 404 || err?.status === 501 || err?.message?.includes("404")) {
      mockStore.resume(id);
      return;
    }
    throw err;
  }
}

// Data quality and lineage (contracts 0019, 0020)
export type {
  QualityExpect,
  QualityLatestResult,
  QualityCheckItem,
  QualityHistoryItem,
  TableQualityResponse,
  LineageVia,
  LineageNode,
  LineageEdge,
  LineageGraph,
} from "./mocks/lineage";
import {
  isMockEnabled as isLineageMock,
  getMockTableQuality,
  getMockLineage,
  type TableQualityResponse,
  type LineageGraph,
} from "./mocks/lineage";

export async function getTableQuality(ws: string, tableId: string): Promise<TableQualityResponse> {
  if (isLineageMock()) {
    return getMockTableQuality(tableId);
  }
  try {
    return await json<TableQualityResponse>(send("GET", `${W(ws)}/tables/${enc(tableId)}/quality`));
  } catch (err: any) {
    if (err?.status === 404 || err?.status === 501 || err?.message?.includes("404")) {
      return getMockTableQuality(tableId);
    }
    throw err;
  }
}

export async function getLineage(
  ws: string,
  id: string,
  params?: { direction?: "up" | "down" | "both"; depth?: number },
): Promise<LineageGraph> {
  if (isLineageMock()) {
    return getMockLineage(id, params);
  }
  const q = new URLSearchParams();
  if (params?.direction) q.set("direction", params.direction);
  if (params?.depth) q.set("depth", String(params.depth));
  const query = q.toString() ? `?${q.toString()}` : "";
  try {
    return await json<LineageGraph>(send("GET", `${W(ws)}/securables/${enc(id)}/lineage${query}`));
  } catch (err: any) {
    if (err?.status === 404 || err?.status === 501 || err?.message?.includes("404")) {
      return getMockLineage(id, params);
    }
    throw err;
  }
}

// Alerts API (contract 0019)
export type {
  AlertOperator,
  AlertState,
  AlertVerdict,
  AlertCondition,
  AlertNotify,
  Alert,
  AlertDraft,
  AlertHistoryEntry,
  AlertCheckResult,
} from "./mocks/alerts";
import {
  alertMockStore,
  evaluateCondition as evalCondition,
  formatNotifySummary as formatAlertNotify,
  type Alert,
  type AlertDraft,
  type AlertHistoryEntry,
  type AlertCheckResult,
} from "./mocks/alerts";
export { evalCondition, formatAlertNotify };

export async function listAlerts(ws: string, query?: string): Promise<Alert[]> {
  if (isMockEnabled()) {
    return alertMockStore.list(ws, query);
  }
  const q = query ? `?q=${encodeURIComponent(query)}` : "";
  try {
    const res = await json<{ items: Alert[] } | Alert[]>(send("GET", `${W(ws)}/alerts${q}`));
    return Array.isArray(res) ? res : res.items;
  } catch (err: any) {
    if (err?.status === 404 || err?.status === 501 || err?.message?.includes("404")) {
      return alertMockStore.list(ws, query);
    }
    throw err;
  }
}

export async function getAlert(ws: string, id: string): Promise<Alert> {
  if (isMockEnabled()) {
    const a = alertMockStore.get(ws, id);
    if (!a) throw new ApiError(404, "Alert not found");
    return a;
  }
  try {
    return await json<Alert>(send("GET", `${W(ws)}/alerts/${enc(id)}`));
  } catch (err: any) {
    if (err?.status === 404 || err?.status === 501 || err?.message?.includes("404")) {
      const a = alertMockStore.get(ws, id);
      if (a) return a;
    }
    throw err;
  }
}

export async function createAlert(ws: string, draft: AlertDraft): Promise<Alert> {
  if (isMockEnabled()) {
    return alertMockStore.create(ws, draft);
  }
  try {
    return await json<Alert>(send("POST", `${W(ws)}/alerts`, draft));
  } catch (err: any) {
    if (err?.status === 404 || err?.status === 501 || err?.message?.includes("404")) {
      return alertMockStore.create(ws, draft);
    }
    throw err;
  }
}

export async function updateAlert(ws: string, id: string, draft: Partial<AlertDraft>): Promise<Alert> {
  if (isMockEnabled()) {
    return alertMockStore.update(ws, id, draft);
  }
  try {
    return await json<Alert>(send("PUT", `${W(ws)}/alerts/${enc(id)}`, draft));
  } catch (err: any) {
    if (err?.status === 404 || err?.status === 501 || err?.message?.includes("404")) {
      return alertMockStore.update(ws, id, draft);
    }
    throw err;
  }
}

export async function deleteAlert(ws: string, id: string): Promise<void> {
  if (isMockEnabled()) {
    alertMockStore.delete(ws, id);
    return;
  }
  try {
    await send("DELETE", `${W(ws)}/alerts/${enc(id)}`);
  } catch (err: any) {
    if (err?.status === 404 || err?.status === 501 || err?.message?.includes("404")) {
      alertMockStore.delete(ws, id);
      return;
    }
    throw err;
  }
}

export async function checkAlert(ws: string, id: string): Promise<AlertCheckResult> {
  if (isMockEnabled()) {
    return alertMockStore.check(ws, id);
  }
  try {
    return await json<AlertCheckResult>(send("POST", `${W(ws)}/alerts/${enc(id)}/check`, {}));
  } catch (err: any) {
    if (err?.status === 404 || err?.status === 501 || err?.message?.includes("404")) {
      return alertMockStore.check(ws, id);
    }
    throw err;
  }
}

export async function pauseAlert(ws: string, id: string): Promise<Alert> {
  if (isMockEnabled()) {
    return alertMockStore.pause(ws, id);
  }
  try {
    return await json<Alert>(send("PUT", `${W(ws)}/alerts/${enc(id)}/pause`, {}));
  } catch (err: any) {
    if (err?.status === 404 || err?.status === 501 || err?.message?.includes("404")) {
      return alertMockStore.pause(ws, id);
    }
    throw err;
  }
}

export async function resumeAlert(ws: string, id: string): Promise<Alert> {
  if (isMockEnabled()) {
    return alertMockStore.resume(ws, id);
  }
  try {
    return await json<Alert>(send("PUT", `${W(ws)}/alerts/${enc(id)}/resume`, {}));
  } catch (err: any) {
    if (err?.status === 404 || err?.status === 501 || err?.message?.includes("404")) {
      return alertMockStore.resume(ws, id);
    }
    throw err;
  }
}

export async function getAlertHistory(ws: string, id: string): Promise<AlertHistoryEntry[]> {
  if (isMockEnabled()) {
    return alertMockStore.history(ws, id);
  }
  try {
    const res = await json<{ items: AlertHistoryEntry[] } | AlertHistoryEntry[]>(
      send("GET", `${W(ws)}/alerts/${enc(id)}/history`),
    );
    return Array.isArray(res) ? res : res.items;
  } catch (err: any) {
    if (err?.status === 404 || err?.status === 501 || err?.message?.includes("404")) {
      return alertMockStore.history(ws, id);
    }
    throw err;
  }
}

// Function schemas visible and executable by the current caller.
export type FunctionTool = { name: string; description: string; input_schema: unknown };
export const functionTools = async (ws: string) => (await json<{ items: FunctionTool[] }>(send("GET", `${W(ws)}/functions`))).items;
// Serving and feature-store contract (0017).
export interface ServingDefinition { model: string; version?: string; alias?: string; compute: string | null; memory_mb: number; cpu_millis: number; idle_minutes: number; min_instances: number; env: Record<string, string> }
export interface ServingEndpoint { id: string; name: string; state: "stopped" | "starting" | "ready" | "failed"; model: string; version: string; compute: string | null; replicas: number; last_request_ms: number | null; requests_24h: number; errors_24h: number; p50_ms: number | null; p95_ms: number | null; error: string | null; parent_id?: string; signature?: unknown }
export interface FeatureDefinition { entities: { name: string; key: string; type: string }[]; source: string; timestamp: string; features: { name: string; type: string; description: string }[]; ttl_hours: number | null; online: boolean }
export const servingList = (ws: string) => json<{ items: ServingEndpoint[] }>(send("GET", `${W(ws)}/serving`));
export const servingGet = (ws: string, id: string) => json<ServingEndpoint>(send("GET", `${W(ws)}/serving/${enc(id)}`));
export const servingPower = (ws: string, id: string, start: boolean) => none(send("POST", `${W(ws)}/serving/${enc(id)}/${start ? "start" : "stop"}`));
export const servingLogs = (ws: string, id: string) => json<{ lines: string[] }>(send("GET", `${W(ws)}/serving/${enc(id)}/logs?tail=200`));
export const servingInvoke = (ws: string, id: string, body: object) => json<unknown>(send("POST", `${W(ws)}/serving/${enc(id)}/invocations`, body));
export const createServing = (ws: string, parent_id: string, name: string, definition: ServingDefinition) => json<Securable>(send("POST", `${W(ws)}/securables`, { kind: "endpoint", parent_id, name, definition }));
export const createFeature = (ws: string, parent_id: string, name: string, definition: FeatureDefinition) => json<Securable>(send("POST", `${W(ws)}/securables`, { kind: "feature_view", parent_id, name, definition }));
export const materializeFeature = (ws: string, id: string) => json<{ id: string }>(send("POST", `${W(ws)}/features/${enc(id)}/materialize`, {}));
export const onlineFeatures = (ws: string, views: string[], entities: object[]) => json<{ rows: object[] }>(send("POST", `${W(ws)}/features/online`, { views, entities }));
// Knowledge bases. These calls use the routes recorded in proposal 0018.
export type KnowledgeSource = { kind: "volume"; path: string; globs: string[] } | { kind: "table"; path: string; text_column: string; id_column: string };
export type KnowledgeStrategy = { kind: "hybrid"; embedding: string; chunk: { size: number; overlap: number } } | { kind: "tree" } | { kind: "graph"; extractor: string };
export interface KnowledgeDefinition { description: string; sources: KnowledgeSource[]; strategies: KnowledgeStrategy[]; refresh: { mode: "manual" } }
export interface KnowledgeResult { text: string; source: string; path: string; section: string; score: number; strategy: string }
export const createKnowledge = (ws: string, parent_id: string, name: string, definition: KnowledgeDefinition) =>
  json<Securable>(send("POST", `${W(ws)}/securables`, { kind: "knowledge_base", parent_id, name, definition }));
export const knowledgeIndex = (ws: string, id: string) => json<Run>(send("POST", `${W(ws)}/knowledge/${enc(id)}/index`, {}));
export const knowledgeSearch = (ws: string, id: string, query: string, strategy: string) =>
  json<{ items: KnowledgeResult[]; trace_id: string }>(send("POST", `${W(ws)}/knowledge/${enc(id)}/search`, { query, strategy, k: 8, filters: {} }));
export const knowledgeOutline = (ws: string, id: string, path: string) =>
  json<{ items: { node_id: string; title: string; level: number }[] }>(send("GET", `${W(ws)}/knowledge/${enc(id)}/outline?path=${enc(path)}`));
export const knowledgeSection = (ws: string, id: string, path: string, node: string) =>
  json<{ text: string }>(send("GET", `${W(ws)}/knowledge/${enc(id)}/section?path=${enc(path)}&node_id=${enc(node)}`));
export const knowledgeModels = (ws: string) => json<{ data: { id: string; kind: string }[] }>(send("GET", `${W(ws)}/gateway/v1/models`));

// Connections and Ingestion (proposal 0020)
export type ConnectionKind = "postgres" | "mysql" | "http" | "s3" | "sheets";

export interface Connection {
  name: string;
  kind: ConnectionKind;
  host: string;
  port?: number;
  database?: string;
  username?: string;
  secret?: string;
  allowed_hosts?: string[];
  last_tested_ms?: number | null;
  status?: "ok" | "failed" | "untested";
  used_by?: string[];
  created_ms?: number;
}

export interface ConnectionTestResult {
  ok: boolean;
  message?: string;
  latency_ms?: number;
  tables?: string[];
  columns?: string[];
  rows?: (string | number | boolean | null)[][];
}

export interface CreateConnectionRequest {
  name: string;
  kind: ConnectionKind;
  host: string;
  port?: number;
  database?: string;
  username?: string;
  secret: string;
  allowed_hosts?: string[];
}

export interface IngestRequest {
  connection: string;
  source: {
    tables?: string[];
    query?: string;
    endpoint?: string;
  };
  target: string;
  mode: "replace" | "append" | "merge";
  key?: string;
}

export const connections = async (ws: string): Promise<Connection[]> => {
  if (mockConnections.isMockActive()) return mockConnections.getConnections(ws);
  try {
    const res = await json<{ items: Connection[] }>(send("GET", `${W(ws)}/connections`));
    return res.items;
  } catch (err) {
    if (mockConnections.shouldFallback(err)) return mockConnections.getConnections(ws);
    throw err;
  }
};

export const createConnection = async (ws: string, body: CreateConnectionRequest): Promise<Connection> => {
  if (mockConnections.isMockActive()) return mockConnections.createConnection(ws, body);
  try {
    return await json<Connection>(send("POST", `${W(ws)}/connections`, body));
  } catch (err) {
    if (mockConnections.shouldFallback(err)) return mockConnections.createConnection(ws, body);
    throw err;
  }
};

export const deleteConnection = async (ws: string, name: string): Promise<void> => {
  if (mockConnections.isMockActive()) return mockConnections.deleteConnection(ws, name);
  try {
    await send("DELETE", `${W(ws)}/connections/${enc(name)}`);
  } catch (err) {
    if (mockConnections.shouldFallback(err)) return mockConnections.deleteConnection(ws, name);
    throw err;
  }
};

export const testConnection = async (
  ws: string,
  name: string,
  options?: { table?: string; query?: string }
): Promise<ConnectionTestResult> => {
  if (mockConnections.isMockActive()) return mockConnections.testConnection(ws, name, options);
  try {
    return await json<ConnectionTestResult>(send("POST", `${W(ws)}/connections/${enc(name)}/test`, options ?? {}));
  } catch (err) {
    if (mockConnections.shouldFallback(err)) return mockConnections.testConnection(ws, name, options);
    throw err;
  }
};

export const submitIngest = async (ws: string, body: IngestRequest): Promise<Run> => {
  if (mockConnections.isMockActive()) return mockConnections.submitIngest(ws, body);
  try {
    return await json<Run>(send("POST", `${W(ws)}/ingest`, body));
  } catch (err) {
    if (mockConnections.shouldFallback(err)) return mockConnections.submitIngest(ws, body);
    throw err;
  }
};

// Notebooks and kernel lifecycle (proposal 0020).
export type KernelState = "starting" | "idle" | "busy" | "stopped";
export interface Kernel {
  id: string;
  workspace_id?: string;
  name?: string;
  compute: string;
  compute_name?: string;
  state: KernelState;
  created_at_ms?: number;
  created_ms?: number;
  last_activity_ms?: number;
  last_active_ms?: number;
  idle_seconds?: number;
  environment?: string;
}
export interface CreateKernelRequest {
  compute?: string;
  environment?: string;
  name?: string;
}
export { standardNotebookTemplate };

export const listKernels = async (ws: string): Promise<Kernel[]> => {
  if (isKernelMock()) return mockListKernels(ws);
  try {
    return (await json<{ items: Kernel[] }>(send("GET", `${W(ws)}/kernels`))).items;
  } catch (e) {
    if (isKernelMock()) return mockListKernels(ws);
    throw e;
  }
};

export const kernels = listKernels;

export const getKernel = async (ws: string, id: string): Promise<Kernel> => {
  if (isKernelMock()) return mockGetKernel(id);
  try {
    return await json<Kernel>(send("GET", `${W(ws)}/kernels/${enc(id)}`));
  } catch (e) {
    if (isKernelMock()) return mockGetKernel(id);
    throw e;
  }
};

export const startKernel = async (
  ws: string,
  computeOrReq: string | { compute?: string; environment?: string; name?: string } = {},
  environment?: string,
  computeName?: string
): Promise<Kernel> => {
  const compute = typeof computeOrReq === "string" ? computeOrReq : (computeOrReq.compute || "default");
  const env = typeof computeOrReq === "string" ? environment : computeOrReq.environment;
  if (isKernelMock()) return mockStartKernel(ws, compute, env, computeName);
  try {
    return await json<Kernel>(send("POST", `${W(ws)}/kernels`, { compute, environment: env }));
  } catch (e) {
    if (isKernelMock()) return mockStartKernel(ws, compute, env, computeName);
    throw e;
  }
};

export const stopKernel = async (ws: string, id: string): Promise<void> => {
  if (isKernelMock()) return mockStopKernel(id);
  try {
    await none(send("DELETE", `${W(ws)}/kernels/${enc(id)}`));
  } catch (e) {
    if (isKernelMock()) return mockStopKernel(id);
    throw e;
  }
};

export const deleteKernel = stopKernel;

export const interruptKernel = async (ws: string, id: string): Promise<void> => {
  if (isKernelMock()) return mockInterruptKernel(id);
  try {
    await none(send("POST", `${W(ws)}/kernels/${enc(id)}/interrupt`, {}));
  } catch (e) {
    if (isKernelMock()) return mockInterruptKernel(id);
    throw e;
  }
};

export const restartKernel = async (ws: string, id: string): Promise<Kernel> => {
  if (isKernelMock()) return mockRestartKernel(id);
  try {
    return await json<Kernel>(send("POST", `${W(ws)}/kernels/${enc(id)}/restart`, {}));
  } catch (e) {
    if (isKernelMock()) return mockRestartKernel(id);
    throw e;
  }
};

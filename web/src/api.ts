// The Data API, one function per call. Errors are RFC 9457 problem documents; they become an `ApiError` carrying the
// server's own words, which are written to be shown to a person.

import { signOut, token } from "./auth";
import type { WsRole } from "./roles";

export class ApiError extends Error {
  constructor(
    readonly status: number,
    message: string,
  ) {
    super(message);
  }
}

export type Kind = "catalog" | "schema" | "table" | "volume" | "view" | "experiment" | "model" | "prompt" | "function" | "pipeline" | "feature_view";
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
  role: WsRole;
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
  role: WsRole;
}
export interface Member {
  principal: string;
  role: WsRole;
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
export const audit = async (org: string, limit = 200, object?: string) =>
  (await json<{ items: AuditEntry[] }>(send("GET", `/api/v1/orgs/${enc(org)}/audit?limit=${limit}${object ? `&object=${enc(object)}` : ""}`))).items;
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
export const assignMember = (ws: string, principal: string, role: WsRole) => none(send("PUT", `${W(ws)}/members`, { principal, role }));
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
  /** `null`: the table's files did not record it, which is not the same as zero. */
  values: number | null;
  nulls: number | null;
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
  table_writes?: string[];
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
    table_writes?: string[];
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

export interface Connection {
  id?: string;
  name: string;
  kind: "postgres" | string;
  host?: string;
  port?: number | null;
  database?: string;
  username?: string;
  tls_mode?: "require" | "disable" | string;
  has_ca?: boolean;
  secret?: string;
  allowed_hosts?: string[];
  last_tested_ms?: number | null;
  status?: string;
  created_ms?: number;
  updated_ms?: number;
}
export interface SaveConnectionRequest {
  name?: string;
  kind: "postgres";
  host: string;
  port?: number | null;
  database?: string;
  username?: string;
  password?: string;
  tls_mode?: "require" | "disable";
  ca_pem?: string;
  allowed_hosts?: string[];
}
export interface ConnectionTestResult {
  ok: boolean;
  version?: string;
  message?: string;
  latency_ms?: number;
  tables?: string[];
  run_id?: string;
}
export interface IngestDatabaseRequest {
  connection: string;
  source: { tables?: string[]; query?: string };
  target: string;
  mode: "create" | "replace" | "append" | "merge";
  key?: string;
  target_compute?: string;
}
export const connections = async (ws: string) =>
  (await json<{ items: Connection[] }>(send("GET", `${W(ws)}/connections`))).items;
export const createConnection = (ws: string, body: SaveConnectionRequest) =>
  json<Connection>(send("POST", `${W(ws)}/connections`, body));
export const updateConnection = (ws: string, name: string, body: SaveConnectionRequest) =>
  json<Connection>(send("PUT", `${W(ws)}/connections/${enc(name)}`, body));
export const deleteConnection = (ws: string, name: string) =>
  send("DELETE", `${W(ws)}/connections/${enc(name)}`).then(() => undefined);
export const testConnection = (ws: string, name: string, target_compute?: string) =>
  json<ConnectionTestResult>(send("POST", `${W(ws)}/connections/${enc(name)}/test`, target_compute ? { target_compute } : {}));
export const ingestDatabase = (ws: string, body: IngestDatabaseRequest) =>
  json<Run>(send("POST", `${W(ws)}/ingest`, body));

/** Opens the person's session for MLflow's own screens (a cookie for `/mlflow-ui/`), before they are framed. */
export const openMlflowUi = (ws: string) => json<{ ticket: string; expires_ms: number }>(send("POST", `${W(ws)}/mlflow-ui/session`, {}));
/** Ends the person's MLflow sessions here (signing out), so the next person at this browser finds nothing open. Never fails the sign-out. */

export interface PipelineParam {
  name: string;
  type: "string" | "number" | "boolean" | "date";
  default?: unknown;
  description?: string;
}

export interface PipelineStep {
  id: string;
  kind: "sql" | "job" | "import" | "check" | "ingest";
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
  max_active_runs?: number;
  params?: PipelineParam[];
  notify?: string | string[] | null;
  webhook_ref?: string | null;
  /** Short labels to group and filter by. */
  tags?: string[];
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
export type PipelineRunState = "queued" | "running" | "success" | "failed";
export type PipelineStepState = "none" | "queued" | "running" | "success" | "failed" | "upstream_failed" | "skipped";
export type PipelineTrigger = "manual" | "schedule" | "api" | "backfill";
export type PipelineLifecycleState = "starting" | "active" | "paused";

export interface PipelineLastRun {
  id: string;
  state: PipelineRunState;
  started_ms: number;
  duration_ms: number;
}

export interface PipelineSummary {
  id: string;
  name: string;
  path: string;
  description?: string;
  owner: string;
  schedule: string | null;
  paused: boolean;
  state?: PipelineLifecycleState;
  steps: number;
  last_run: PipelineLastRun | null;
  /** The states of the newest runs, newest first (the server sends only the states). */
  recent_runs?: PipelineRunState[];
  /** Runs that failed in the last 24 hours, however it went since. */
  failed_runs_24h?: number;
  tags?: string[];
  next_run_ms: number | null;
}

export interface PipelineStepRun {
  id: string;
  state: PipelineStepState;
  loamz_run_id: string | null;
  tries: number;
  started_ms?: number | null;
  finished_ms?: number | null;
}

export interface PipelineRun {
  id: string;
  state: PipelineRunState;
  trigger: PipelineTrigger;
  params?: Record<string, unknown> | null;
  started_ms: number;
  finished_ms?: number | null;
  duration_ms: number;
  steps: PipelineStepRun[];
}

export interface PipelineDetail {
  id: string;
  name: string;
  path: string;
  owner: string;
  schedule: string | null;
  paused: boolean;
  state?: PipelineLifecycleState;
  definition: PipelineDefinition;
}

export async function listPipelines(
  ws: string,
  params?: { q?: string; state?: string; limit?: number },
): Promise<PipelineSummary[]> {
  const q = new URLSearchParams();
  if (params?.q) q.set("q", params.q);
  if (params?.state) q.set("state", params.state);
  if (params?.limit) q.set("limit", String(params.limit));
  const query = q.toString() ? `?${q.toString()}` : "";
  const res = await json<{ items: PipelineSummary[] }>(send("GET", `${W(ws)}/pipelines${query}`));
  return res.items;
}

export async function getPipelineDetail(ws: string, id: string): Promise<PipelineDetail> {
  return await json<PipelineDetail>(send("GET", `${W(ws)}/pipelines/${enc(id)}`));
}

export async function listPipelineRuns(
  ws: string,
  id: string,
  params?: { limit?: number; before_ms?: number },
): Promise<PipelineRun[]> {
  const q = new URLSearchParams();
  if (params?.limit) q.set("limit", String(params.limit));
  if (params?.before_ms) q.set("before_ms", String(params.before_ms));
  const query = q.toString() ? `?${q.toString()}` : "";
  const res = await json<{ items: PipelineRun[] }>(send("GET", `${W(ws)}/pipelines/${enc(id)}/runs${query}`));
  return res.items;
}

export async function runPipeline(ws: string, id: string, params?: Record<string, unknown>): Promise<{ id: string }> {
  return await json<{ id: string }>(send("POST", `${W(ws)}/pipelines/${enc(id)}/runs`, params ? { params } : {}));
}

export async function backfillPipeline(
  ws: string,
  id: string,
  body: { from: string; to: string; reprocess?: "none" | "failed" | "completed"; params?: Record<string, unknown> },
): Promise<{ id: string; runs: number }> {
  return await json<{ id: string; runs: number }>(send("POST", `${W(ws)}/pipelines/${enc(id)}/backfills`, body));
}

/** How many runs a backfill of this range would make; nothing starts. */
export async function previewBackfill(
  ws: string,
  id: string,
  body: { from: string; to: string; reprocess?: "none" | "failed" | "completed" },
): Promise<{ runs: number }> {
  return await json<{ runs: number }>(send("POST", `${W(ws)}/pipelines/${enc(id)}/backfills`, { ...body, dry_run: true }));
}

export async function cancelPipelineRun(ws: string, id: string, runId: string): Promise<void> {
  await none(send("POST", `${W(ws)}/pipelines/${enc(id)}/runs/${enc(runId)}/cancel`, {}));
}

export async function retryPipelineStep(ws: string, id: string, runId: string, stepId: string): Promise<void> {
  await none(send("POST", `${W(ws)}/pipelines/${enc(id)}/runs/${enc(runId)}/steps/${enc(stepId)}/retry`, {}));
}

export async function pausePipeline(ws: string, id: string): Promise<void> {
  await none(send("PUT", `${W(ws)}/pipelines/${enc(id)}/pause`, {}));
}

export async function resumePipeline(ws: string, id: string): Promise<void> {
  await none(send("PUT", `${W(ws)}/pipelines/${enc(id)}/resume`, {}));
}

// Data quality and lineage (contracts 0019, 0020)
export interface QualityExpect {
  column: string;
  op: string;
  value: string | number;
}

export interface QualityLatestResult {
  run_key: string;
  passed: boolean;
  value: string;
  at_ms: number;
}

export interface QualityCheckItem {
  pipeline_id: string;
  pipeline_name: string;
  step_id: string;
  sql: string;
  expect: QualityExpect;
  on_fail: "fail" | "warn" | string;
  latest: QualityLatestResult | null;
}

export interface QualityHistoryItem {
  pipeline_id: string;
  pipeline_name: string;
  step_id: string;
  run_key: string;
  passed: boolean;
  value: string;
  at_ms: number;
}

export interface TableQualityResponse {
  table_id: string;
  checks: QualityCheckItem[];
  history: QualityHistoryItem[];
}

export interface LineageVia {
  kind: "pipeline" | "run" | "job" | "sql" | string;
  id: string;
  name: string;
  who?: string;
}

export interface LineageNode {
  id: string;
  kind: "table" | "view" | "volume" | "model" | "feature_view" | "endpoint" | string;
  name: string;
  path: string;
}

export interface LineageEdge {
  src: string;
  dst: string;
  via: LineageVia;
  last_ms: number;
  count: number;
}

export interface LineageGraph {
  nodes: LineageNode[];
  edges: LineageEdge[];
}

export async function getTableQuality(ws: string, tableId: string): Promise<TableQualityResponse> {
  return await json<TableQualityResponse>(send("GET", `${W(ws)}/tables/${enc(tableId)}/quality`));
}

export async function getLineage(
  ws: string,
  id: string,
  params?: { direction?: "up" | "down" | "both"; depth?: number },
): Promise<LineageGraph> {
  const q = new URLSearchParams();
  if (params?.direction) q.set("direction", params.direction);
  if (params?.depth) q.set("depth", String(params.depth));
  const query = q.toString() ? `?${q.toString()}` : "";
  return await json<LineageGraph>(send("GET", `${W(ws)}/securables/${enc(id)}/lineage${query}`));
}

// Alerts API (contract 0019)
export type AlertOperator = ">" | ">=" | "<" | "<=" | "==" | "!=" | "rows_exist" | "no_rows";
export type AlertState = "active" | "paused";
export type AlertVerdict = "ok" | "triggered" | "error";

export interface AlertCondition {
  column?: string;
  op: AlertOperator;
  value?: number | string;
}

export type AlertNotify =
  | { kind: "webhook"; ref: string; to?: never }
  | { kind: "email"; to: string[]; ref?: never };

export interface Alert {
  id: string;
  workspace_id: string;
  name: string;
  owner: string;
  sql?: string;
  condition?: AlertCondition;
  cadence_kind: "cron" | "interval";
  cadence: string;
  notify?: AlertNotify;
  state: AlertState;
  last_checked_ms?: number | null;
  last_state?: AlertVerdict | "" | null;
  last_value?: string | number | null;
  last_error?: string;
  next_run_ms?: number;
  redacted?: boolean;
  shared?: boolean;
  created_ms: number;
  updated_ms: number;
}

export interface AlertDraft {
  name: string;
  sql: string;
  condition: AlertCondition;
  cron?: string;
  interval_seconds?: number;
  notify: AlertNotify;
  shared?: boolean;
}

export interface AlertHistoryEntry {
  id: string;
  alert_id: string;
  checked_ms: number;
  verdict: AlertVerdict;
  value: string | number | null;
  error?: string | null;
}

export interface AlertCheckResult {
  alert_id: string;
  verdict: AlertVerdict;
  checked_ms: number;
  value: string | number | null;
  error?: string | null;
  rows?: Record<string, unknown>[];
}

export function evalCondition(
  condition: AlertCondition,
  rows: Record<string, unknown>[],
): { verdict: "ok" | "triggered"; value: string | number | null } {
  if (condition.op === "rows_exist") {
    const triggered = rows.length > 0;
    return { verdict: triggered ? "triggered" : "ok", value: rows.length };
  }
  if (condition.op === "no_rows") {
    const triggered = rows.length === 0;
    return { verdict: triggered ? "triggered" : "ok", value: rows.length };
  }
  if (rows.length === 0) {
    return { verdict: "ok", value: null };
  }
  const firstRow = rows[0]!;
  let rawVal: unknown;
  if (condition.column && condition.column in firstRow) {
    rawVal = firstRow[condition.column];
  } else {
    const values = Object.values(firstRow);
    rawVal = values.length > 0 ? values[0] : null;
  }
  const numRow = Number(rawVal);
  const numTarget = Number(condition.value);
  const isNumeric = !isNaN(numRow) && !isNaN(numTarget) && condition.value !== "" && condition.value !== undefined;
  let triggered = false;
  switch (condition.op) {
    case ">":
      triggered = isNumeric ? numRow > numTarget : String(rawVal) > String(condition.value ?? "");
      break;
    case ">=":
      triggered = isNumeric ? numRow >= numTarget : String(rawVal) >= String(condition.value ?? "");
      break;
    case "<":
      triggered = isNumeric ? numRow < numTarget : String(rawVal) < String(condition.value ?? "");
      break;
    case "<=":
      triggered = isNumeric ? numRow <= numTarget : String(rawVal) <= String(condition.value ?? "");
      break;
    case "==":
      triggered = isNumeric ? numRow === numTarget : String(rawVal) === String(condition.value ?? "");
      break;
    case "!=":
      triggered = isNumeric ? numRow !== numTarget : String(rawVal) !== String(condition.value ?? "");
      break;
  }
  return { verdict: triggered ? "triggered" : "ok", value: rawVal as string | number | null };
}

export function formatAlertNotify(notify: AlertNotify | null | undefined): string {
  if (!notify) return "Hidden";
  if (notify.kind === "webhook") return `Webhook: ${notify.ref}`;
  if (notify.kind === "email") return `Email: ${notify.to.join(", ")}`;
  return "Hidden";
}

export async function listAlerts(ws: string, query?: string): Promise<Alert[]> {
  const q = query ? `?q=${encodeURIComponent(query)}` : "";
  const res = await json<{ items: Alert[] } | Alert[]>(send("GET", `${W(ws)}/alerts${q}`));
  return Array.isArray(res) ? res : res.items;
}

export async function getAlert(ws: string, id: string): Promise<Alert> {
  return await json<Alert>(send("GET", `${W(ws)}/alerts/${enc(id)}`));
}

export async function createAlert(ws: string, draft: AlertDraft): Promise<Alert> {
  return await json<Alert>(send("POST", `${W(ws)}/alerts`, draft));
}

export async function updateAlert(ws: string, id: string, draft: Partial<AlertDraft>): Promise<Alert> {
  return await json<Alert>(send("PUT", `${W(ws)}/alerts/${enc(id)}`, draft));
}

export async function deleteAlert(ws: string, id: string): Promise<void> {
  await none(send("DELETE", `${W(ws)}/alerts/${enc(id)}`));
}

export async function checkAlert(ws: string, id: string): Promise<Alert> {
  return await json<Alert>(send("POST", `${W(ws)}/alerts/${enc(id)}/check`, {}));
}

export async function pauseAlert(ws: string, id: string): Promise<void> {
  await none(send("PUT", `${W(ws)}/alerts/${enc(id)}/pause`, {}));
}

export async function resumeAlert(ws: string, id: string): Promise<void> {
  await none(send("PUT", `${W(ws)}/alerts/${enc(id)}/resume`, {}));
}

export async function getAlertHistory(ws: string, id: string): Promise<AlertHistoryEntry[]> {
  const res = await json<{ items: AlertHistoryEntry[] } | AlertHistoryEntry[]>(
    send("GET", `${W(ws)}/alerts/${enc(id)}/history`),
  );
  return Array.isArray(res) ? res : res.items;
}

// Function schemas visible and executable by the current caller.
export type FunctionTool = { name: string; description: string; input_schema: unknown };
export const functionTools = async (ws: string) => (await json<{ items: FunctionTool[] }>(send("GET", `${W(ws)}/functions`))).items;
// Serving and feature-store contract (0017).
/** `version` and `alias` are one or the other: the server answers the unused one as null. */
export interface ServingDefinition { model: string; version?: string | null; alias?: string | null; compute: string | null; memory_mb: number; cpu_millis: number; idle_minutes: number; min_instances: number; env: Record<string, string>; feature_views?: string[] }
/** What a serving endpoint is saved as, and how it is doing: `model` and `version` echo the saved reference (`version` holds the alias when one was saved). */
export interface ServingEndpoint { id: string; name: string; parent_id: string; definition: ServingDefinition; state: "stopped" | "starting" | "ready" | "failed"; model: string; version: string | null; compute: string | null; replicas: number; last_request_ms: number | null; requests_24h: number; errors_24h: number; p50_ms: number | null; p95_ms: number | null; error: string | null; signature?: unknown }
export interface FeatureDefinition { entities: { name: string; key: string; type: string }[]; source: string; timestamp: string; features: { name: string; type: string; description: string }[]; ttl_hours: number | null; online: boolean; connection: string | null }
/** A feature view as the server lists it: the definition's `connection` is null for those who may only read it. */
export interface FeatureView { id: string; name: string; parent_id: string; owner: string; definition: FeatureDefinition; online: boolean; can_modify: boolean; last_materialized_ms: number | null }
/** `state` is `none` (not online), `ready` (it answers; `entities` are stored, the newest written at `written_ms`) or `unreachable`. */
export interface FeatureViewDetail extends FeatureView { store: { state: "none" | "ready" | "unreachable"; entities?: number; written_ms?: number | null } }
export interface FeatureRun { run_id: string; op: "materialize" | "historical"; state: string; requested_by: string; created_ms: number; started_ms: number; finished_ms: number; rows: number | null }
export type FeatureRow = Record<string, string | number | boolean | null>;
export const servingList = (ws: string) => json<{ items: ServingEndpoint[] }>(send("GET", `${W(ws)}/serving`));
export const servingGet = (ws: string, id: string) => json<ServingEndpoint>(send("GET", `${W(ws)}/serving/${enc(id)}`));
export const servingPower = (ws: string, id: string, start: boolean) => none(send("POST", `${W(ws)}/serving/${enc(id)}/${start ? "start" : "stop"}`));
export const servingLogs = (ws: string, id: string) => json<{ lines: string[] }>(send("GET", `${W(ws)}/serving/${enc(id)}/logs?tail=200`));
export const updateServing = (ws: string, id: string, definition: ServingDefinition) => none(send("PUT", `${W(ws)}/serving/${enc(id)}`, definition));
/** One scoring call, answered as it came: the model server's own status and body, or the server's refusal (503 still starting, 504 no answer in time, and so on). */
export interface ServingAnswer { status: number; ms: number; text: string; refused: boolean }
export async function servingInvoke(ws: string, id: string, body: string): Promise<ServingAnswer> {
  const t = await token();
  if (!t) {
    await signOut();
    throw new ApiError(401, "Sign in to continue.");
  }
  const started = performance.now();
  const res = await fetch(`${W(ws)}/serving/${enc(id)}/invocations`, { method: "POST", headers: { Authorization: `Bearer ${t}`, "Content-Type": "application/json" }, body });
  if (res.status === 401) throw new ApiError(401, "Your session ended. Sign in again.");
  const raw = await res.text();
  const ms = Math.round(performance.now() - started);
  const refused = (res.headers.get("content-type") ?? "").includes("problem+json");
  if (refused) {
    try {
      const detail = (JSON.parse(raw) as { detail?: unknown }).detail;
      if (typeof detail === "string" && detail) return { status: res.status, ms, text: detail, refused };
    } catch {
      /* fall through to the text */
    }
  }
  let text = raw;
  try {
    text = JSON.stringify(JSON.parse(raw), null, 2);
  } catch {
    /* not JSON: shown as it came */
  }
  return { status: res.status, ms, text, refused };
}
export const createServing = (ws: string, parent_id: string, name: string, definition: ServingDefinition) => json<Securable>(send("POST", `${W(ws)}/securables`, { kind: "endpoint", parent_id, name, definition }));
export const createFeature = (ws: string, parent_id: string, name: string, definition: FeatureDefinition) => json<Securable>(send("POST", `${W(ws)}/securables`, { kind: "feature_view", parent_id, name, definition }));
export const featureList = async (ws: string) => (await json<{ items: FeatureView[] }>(send("GET", `${W(ws)}/features`))).items;
export const featureGet = (ws: string, id: string) => json<FeatureViewDetail>(send("GET", `${W(ws)}/features/${enc(id)}`));
export const featureRuns = async (ws: string, id: string) => (await json<{ items: FeatureRun[] }>(send("GET", `${W(ws)}/features/${enc(id)}/runs`))).items;
export const materializeFeature = (ws: string, id: string) => json<{ id: string }>(send("POST", `${W(ws)}/features/${enc(id)}/materialize`, {}));
export const onlineFeatures = (ws: string, views: string[], entities: FeatureRow[]) => json<{ rows: FeatureRow[] }>(send("POST", `${W(ws)}/features/online`, { views, entities }));
// Knowledge bases (proposal 0018). A hybrid strategy takes the name of an embedding endpoint of the gateway (`embedding`, once, at the top); a graph
// strategy takes the name of a chat endpoint (`extractor`).
export type KnowledgeSource = { kind: "volume"; path: string; globs: string[] } | { kind: "table"; path: string; text_column: string; id_column: string };
export type KnowledgeStrategy = { kind: "hybrid"; chunk: { size: number; overlap: number } } | { kind: "tree" } | { kind: "graph"; extractor: string };
/** When an index is made again: when a person asks, or when the server finds that a source's files changed (looked at every 15 minutes, as the owner). */
export type KnowledgeRefresh = "manual" | "on_change";
export interface KnowledgeDefinition { description: string; sources: KnowledgeSource[]; strategies: KnowledgeStrategy[]; refresh: { mode: KnowledgeRefresh }; embedding?: string }
export interface KnowledgeResult { text: string; source: string; path: string; section: string; score: number; strategy: string }
export type KnowledgeState = "not_indexed" | "indexing" | "ready" | "failed";
/** What `GET /knowledge/{id}` says: the numbers and state for anyone who may read it, the definition (sources and models) only for those who may modify it. */
export interface Knowledge {
  id: string; name: string; description: string; strategies: ("hybrid" | "tree" | "graph")[];
  state: KnowledgeState; documents: number; chunks: number; indexed_ms: number | null;
  /** `left_out` are the first files the newest index did not take, with the reason (`left_out_count` are all of them): a person is never told "ready" while a folder is half missing. */
  last_run: { run_id: string; state: string; error: string; at_ms: number; automatic: boolean; left_out_count: number; left_out: { path: string; reason: string }[] } | null;
  /** How it is refreshed; only those who may change it are told when it was last looked at (`checked_ms`) and, when something held the look back, why (`note`). */
  refresh: { mode: KnowledgeRefresh; checked_ms?: number | null; note?: string };
  definition?: KnowledgeDefinition;
}
export const createKnowledge = (ws: string, parent_id: string, name: string, definition: KnowledgeDefinition) =>
  json<Securable>(send("POST", `${W(ws)}/securables`, { kind: "knowledge_base", parent_id, name, definition }));
export const knowledge = (ws: string, id: string) => json<Knowledge>(send("GET", `${W(ws)}/knowledge/${enc(id)}`));
/** `rebuild` indexes every document again from scratch (after the embedding endpoint's model changed). */
export const knowledgeIndex = (ws: string, id: string, rebuild = false) => json<{ id: string; state: string }>(send("POST", `${W(ws)}/knowledge/${enc(id)}/index`, { rebuild }));
export const knowledgeSearch = (ws: string, id: string, query: string, strategy: string) =>
  json<{ items: KnowledgeResult[]; trace_id: string }>(send("POST", `${W(ws)}/knowledge/${enc(id)}/search`, { query, strategy, k: 8, filters: {} }));
export const knowledgeOutline = (ws: string, id: string, path: string) =>
  json<{ items: { node_id: string; title: string; level: number }[] }>(send("GET", `${W(ws)}/knowledge/${enc(id)}/outline?path=${enc(path)}`));
export const knowledgeSection = (ws: string, id: string, path: string, node: string) =>
  json<{ text: string }>(send("GET", `${W(ws)}/knowledge/${enc(id)}/section?path=${enc(path)}&node_id=${enc(node)}`));
export const knowledgeModels = (ws: string) => json<{ data: { id: string; kind: string }[] }>(send("GET", `${W(ws)}/gateway/v1/models`));

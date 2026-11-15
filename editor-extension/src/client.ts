// The one place that talks to the Loamz Data API: typed calls, a timeout on each, the editor's token read again for every request, and one
// clear error when the token is missing or refused. The token is never logged or put in an error. No `vscode` import: tested on its own.

import type { Compute, Kernel, Run, SearchHit, Securable, TableColumn } from "./model";

/** The server said no, or could not do it. `message` is the server's own sentence when it sent one. */
export class ApiError extends Error {
  constructor(
    readonly status: number,
    message: string,
  ) {
    super(message);
    this.name = "ApiError";
  }
}

/** There is no usable editor token: the file is missing or empty, or the server refused it. */
export class AuthError extends ApiError {
  constructor(message = "The editor is not signed in, or its token has expired. Open the Workspace again from the console.") {
    super(401, message);
    this.name = "AuthError";
  }
}

export interface ClientConfig {
  baseUrl: string;
  workspace: string;
}

export interface ClientDeps {
  /** The token now, or nothing when there is none. Called for every request. */
  readToken: () => string | undefined | Promise<string | undefined>;
  fetch?: typeof fetch;
  timeoutMs?: number;
}

export interface Prepared {
  url: string;
  init: { method: string; headers: Record<string, string>; body?: string };
}

const enc = encodeURIComponent;

/** The request for one call. Pure: this is what the tests look at. */
export function buildRequest(cfg: ClientConfig, token: string, method: string, path: string, body?: unknown, query?: Record<string, string | number | undefined>): Prepared {
  const q = new URLSearchParams();
  for (const [k, v] of Object.entries(query ?? {})) if (v !== undefined && v !== "") q.set(k, String(v));
  const qs = q.toString();
  const headers: Record<string, string> = { Authorization: `Bearer ${token}`, Accept: "application/json" };
  const init: Prepared["init"] = { method, headers };
  if (body !== undefined) {
    headers["Content-Type"] = "application/json";
    init.body = JSON.stringify(body);
  }
  // A path that starts with /api/ is the server's own (such as /api/v1/me); everything else is below the workspace.
  const root = path.startsWith("/api/") ? "" : `/api/v1/workspaces/${enc(cfg.workspace)}`;
  return { url: `${cfg.baseUrl}${root}${path}${qs ? `?${qs}` : ""}`, init };
}

/** The sentence to show for an error answer: the problem document's `detail`, else a plain line for the status. */
export function problemMessage(status: number, bodyText: string): string {
  try {
    const p = JSON.parse(bodyText) as { detail?: unknown };
    if (typeof p.detail === "string" && p.detail) return p.detail;
  } catch {
    /* not JSON */
  }
  return status >= 500 ? "Something went wrong on the server." : `The request failed (${status}).`;
}

export interface JobRequest {
  title: string;
  script?: string;
  file?: { volume: string; path: string };
  inputs?: string[];
  reads?: string[];
  output?: string;
  target?: string;
  timeout_s?: number;
}

export interface RunFilter {
  kind?: "sql" | "job";
  state?: Run["state"];
  limit?: number;
}

export class LoamzClient {
  private readonly doFetch: typeof fetch;
  private readonly timeoutMs: number;

  constructor(
    private readonly cfg: ClientConfig,
    private readonly deps: ClientDeps,
  ) {
    this.doFetch = deps.fetch ?? fetch;
    this.timeoutMs = deps.timeoutMs ?? 30_000;
  }

  private async call<T>(method: string, path: string, body?: unknown, query?: Record<string, string | number | undefined>, timeoutMs = this.timeoutMs): Promise<T> {
    const token = (await this.deps.readToken())?.trim();
    if (!token) throw new AuthError();
    const { url, init } = buildRequest(this.cfg, token, method, path, body, query);
    const ctl = new AbortController();
    const timer = setTimeout(() => ctl.abort(), timeoutMs);
    let res: Response;
    try {
      res = await this.doFetch(url, { ...init, signal: ctl.signal });
    } catch (e) {
      if ((e as { name?: string }).name === "AbortError") throw new ApiError(0, "The server did not answer in time.");
      throw new ApiError(0, "Could not reach the server.");
    } finally {
      clearTimeout(timer);
    }
    if (res.status === 401) throw new AuthError();
    const text = await res.text();
    if (!res.ok) throw new ApiError(res.status, problemMessage(res.status, text));
    return (text ? JSON.parse(text) : undefined) as T;
  }

  /** Who this editor's token is: the person, as the server knows them. */
  me = async (): Promise<{ subject: string; name: string; email: string }> => this.call("GET", "/api/v1/me");
  /** The git hosts this person has saved a token for (hosts and user names, never tokens). */
  gitSignIns = async (): Promise<{ host: string; username: string }[]> => (await this.call<{ items: { host: string; username: string }[] }>("GET", "/git-credentials")).items;
  computeTargets = async (): Promise<Compute[]> => (await this.call<{ items: Compute[] }>("GET", "/compute/targets")).items;
  startCompute = (id: string): Promise<void> => this.call<void>("POST", `/compute/targets/${enc(id)}/start`, {});

  /** Runs one statement and waits up to `waitS` seconds for it; a statement still running after that comes back unfinished. */
  runStatement = (sql: string, o: { limit: number; target?: string; waitS?: number }): Promise<Run> => {
    const waitS = o.waitS ?? 25;
    return this.call<Run>("POST", "/sql/statements", { sql, limit: o.limit, wait_s: waitS, ...(o.target ? { target: o.target } : {}) }, undefined, waitS * 1000 + 15_000);
  };

  submitJob = (req: JobRequest): Promise<Run> => this.call<Run>("POST", "/runs", req);
  run = (id: string): Promise<Run> => this.call<Run>("GET", `/runs/${enc(id)}`);
  runs = async (f: RunFilter = {}): Promise<Run[]> => (await this.call<{ items: Run[] }>("GET", "/runs", undefined, { kind: f.kind, state: f.state, limit: f.limit })).items;
  cancelRun = (id: string): Promise<Run> => this.call<Run>("POST", `/runs/${enc(id)}/cancel`, {});

  list = async (parent = ""): Promise<Securable[]> => (await this.call<{ items: Securable[] }>("GET", "/securables", undefined, { parent_id: parent })).items;
  search = async (q: string, kind?: string): Promise<SearchHit[]> => (await this.call<{ items: SearchHit[] }>("GET", "/search", undefined, { q, kind })).items;
  tableColumns = async (tableId: string): Promise<TableColumn[]> => {
    const info = await this.call<{ columns: { name: string; type: string | object }[] }>("GET", `/tables/${enc(tableId)}`);
    return info.columns.map((c) => ({ name: c.name, type: typeof c.type === "string" ? c.type : JSON.stringify(c.type) }));
  };

  /** Kernels on compute for notebooks and the Jupyter extension. */
  kernels = async (): Promise<Kernel[]> => (await this.call<{ items: Kernel[] }>("GET", "/kernels")).items;
  getKernel = (id: string): Promise<Kernel> => this.call<Kernel>("GET", `/kernels/${enc(id)}`);
  startKernel = (req: { compute: string; environment?: string }): Promise<Kernel> => this.call<Kernel>("POST", "/kernels", req);
  deleteKernel = (id: string): Promise<void> => this.call<void>("DELETE", `/kernels/${enc(id)}`);
  interruptKernel = (id: string): Promise<void> => this.call<void>("POST", `/kernels/${enc(id)}/interrupt`, {});
  restartKernel = (id: string): Promise<Kernel> => this.call<Kernel>("POST", `/kernels/${enc(id)}/restart`, {});
  kernelGatewayUrl = (): string => `${this.cfg.baseUrl}/api/v1/workspaces/${enc(this.cfg.workspace)}/kernels`;
  kernelChannelsWsUrl = (kernelId: string, token: string): string => {
    const wsProto = this.cfg.baseUrl.startsWith("https") ? "wss" : "ws";
    const host = this.cfg.baseUrl.replace(/^https?:\/\//, "");
    return `${wsProto}://${host}/api/v1/workspaces/${enc(this.cfg.workspace)}/kernels/${enc(kernelId)}/channels?token=${enc(token)}`;
  };
}

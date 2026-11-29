// The optional link from Home to an agents server. The browser calls it with the person's own token; Data's server knows nothing of it.
// Without VITE_AGENTS_URL there is no ask box and Data works as before.

import { eventsOf, type WireEvent } from "./conversation";
import { token } from "./auth";

export const agentsUrl: string | null = ((import.meta.env.VITE_AGENTS_URL as string | undefined) ?? "").replace(/\/$/, "") || null;

/** The body of `POST /api/v1/chat`: one message, the workspace, and the catalogs the person narrowed the question to (none: all they may read). */
export function chatRequest(workspace: string, text: string, catalogs: readonly string[], thread: string) {
  return {
    thread_id: thread,
    messages: [{ role: "user", content: text }],
    data: { workspace, catalogs: [...catalogs] },
  };
}

export async function* ask(base: string, workspace: string, text: string, catalogs: readonly string[], thread: string, signal?: AbortSignal): AsyncGenerator<WireEvent> {
  const t = await token();
  if (!t) throw new Error("Sign in to continue.");
  const init: RequestInit = {
    method: "POST",
    headers: { Authorization: `Bearer ${t}`, "Content-Type": "application/json", Accept: "text/event-stream" },
    body: JSON.stringify(chatRequest(workspace, text, catalogs, thread)),
  };
  if (signal) init.signal = signal;
  yield* eventsOf(await fetch(`${base}/api/v1/chat`, init));
}

// These types follow the Agents public API, not its implementation.
export type Look = { icon: string; color: string };
export type LookCatalog = {
  icons: { id: string; label: string; svg: string }[];
  colors: { id: string; label: string; tone: string }[];
};
export type ToolAccess = Record<string, Record<string, "allow" | "ask">>;
export type Agent = {
  id: string;
  name: string;
  role: string;
  instructions?: string;
  model?: string | null;
  data_workspace?: string | null;
  /** The ids of the catalogs it may reach; empty: no data. */
  data_catalogs?: string[];
  allowed_tools?: string[] | null;
  abilities?: string[];
  tool_access?: ToolAccess;
  avatar?: string | null;
  look?: Look | null;
  pinned_at?: string | null;
  working?: boolean;
  last_active?: string | null;
  last_message?: string | null;
  thread_id?: string | null;
};
export type AgentIn = {
  name: string;
  role: string;
  instructions: string;
  model?: string | null;
  data_workspace: string;
  data_catalogs?: string[];
  abilities?: string[];
  tool_access?: ToolAccess;
  look?: Look | null;
};
export type AgentPatch = {
  data_catalogs?: string[];
  name?: string;
  role?: string;
  instructions?: string;
  model?: string | null;
  default_model?: boolean;
  abilities?: string[];
  tool_access?: ToolAccess;
  look?: Look | null;
  clear_look?: boolean;
};
export type AgentDraft = {
  name: string;
  role: string;
  instructions: string;
  abilities: string[];
  missing: string[];
};
export type MarketplaceListing = {
  id: string;
  kind: string;
  name: string;
  tagline: string;
  description: string;
  icon: string;
  category: string;
  publisher: string;
  trust: string;
  agent_name?: string;
  role?: string;
  instructions?: string;
  wants?: string[];
  provides?: string[];
};
export type AgentRun = { run_id: string; status: string; duration_ms?: number | null; started_at?: string | null };

export class AgentsError extends Error {
  constructor(
    public status: number,
    detail?: string,
  ) {
    super(
      detail ??
        (status === 404
          ? "This item is not available to you."
          : status === 0
            ? "Loamz Agents did not answer: is its server running?"
            : "Could not load from Loamz Agents."),
    );
  }
}

export async function agentsFetch<T>(base: string, path: string, init: RequestInit = {}): Promise<T> {
  const t = await token();
  if (!t) throw new Error("Sign in to continue.");
  const headers = new Headers(init.headers);
  headers.set("Authorization", `Bearer ${t}`);
  if (init.body !== undefined && !headers.has("Content-Type")) {
    headers.set("Content-Type", "application/json");
  }
  let res: Response;
  try {
    res = await fetch(`${base}${path}`, { ...init, headers, signal: AbortSignal.timeout(8000) });
  } catch {
    throw new AgentsError(0);
  }
  if (!res.ok) {
    let detail: string | undefined;
    try {
      const problem = (await res.json()) as { detail?: unknown; title?: unknown };
      if (typeof problem.detail === "string" && problem.detail) detail = problem.detail;
      else if (typeof problem.title === "string" && problem.title) detail = problem.title;
    } catch {
      /* no problem body */
    }
    throw new AgentsError(res.status, detail);
  }
  if (res.status === 204) return undefined as T;
  return res.json() as Promise<T>;
}

/** The person's agents of one Data workspace (an agent belongs to one, or to none). */
export const listAgents = async (base: string, workspace: string) =>
  (await agentsFetch<{ items: Agent[] }>(base, `/api/v1/agents?data_workspace=${encodeURIComponent(workspace)}`)).items;

export const createAgent = (base: string, body: AgentIn) =>
  agentsFetch<Agent>(base, "/api/v1/agents", { method: "POST", body: JSON.stringify(body) });

export const updateAgent = (base: string, id: string, body: AgentPatch) =>
  agentsFetch<Agent>(base, `/api/v1/agents/${encodeURIComponent(id)}`, { method: "PATCH", body: JSON.stringify(body) });

export const deleteAgent = (base: string, id: string) =>
  agentsFetch<void>(base, `/api/v1/agents/${encodeURIComponent(id)}`, { method: "DELETE" });

/** A new conversation of the person's (or an agent's one conversation when `agentId` is given). */
export async function newThread(base: string, agentId?: string): Promise<string> {
  const body = agentId ? { agent_id: agentId } : {};
  return (await agentsFetch<{ id: string }>(base, "/api/v1/threads", { method: "POST", body: JSON.stringify(body) })).id;
}

export const listAgentRuns = async (base: string, thread: string) =>
  (await agentsFetch<{ items: AgentRun[] }>(base, `/api/v1/threads/${encodeURIComponent(thread)}/runs`)).items;

export const draftAgent = (base: string, prompt: string) =>
  agentsFetch<AgentDraft>(base, "/api/v1/agents/draft", { method: "POST", body: JSON.stringify({ prompt }) });

export const pinAgent = (base: string, id: string) =>
  agentsFetch<Agent>(base, `/api/v1/agents/${encodeURIComponent(id)}/pin`, { method: "PUT" });

export const unpinAgent = (base: string, id: string) =>
  agentsFetch<Agent>(base, `/api/v1/agents/${encodeURIComponent(id)}/pin`, { method: "DELETE" });

export const listLooks = (base: string) => agentsFetch<LookCatalog>(base, "/api/v1/agents/looks");

export const listMarketplace = async (base: string, kind?: string) => {
  const qs = kind ? `?kind=${encodeURIComponent(kind)}` : "";
  return (await agentsFetch<{ items: MarketplaceListing[] }>(base, `/api/v1/marketplace${qs}`)).items;
};

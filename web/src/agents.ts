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
export type Agent = { id: string; name: string; role: string; data_workspace?: string | null; allowed_tools?: string[] | null; last_active?: string | null; thread_id?: string | null };
export type AgentTrigger = { name: string; target_name: string; kind?: string; schedule?: string; event_type?: string };
export type AgentRun = { run_id: string; status: string; duration_ms?: number | null; started_at?: string | null };

export class AgentsError extends Error {
  constructor(public status: number) {
    super(status === 404 ? "This item is not available to you." : status === 0 ? "Loamz Agents did not answer: is its server running?" : "Could not load from Loamz Agents.");
  }
}
async function agentsGet<T>(base: string, path: string): Promise<T> {
  const t = await token();
  if (!t) throw new Error("Sign in to continue.");
  // A server that is not there must not leave a page waiting: stop after a few seconds and say so.
  let res: Response;
  try {
    res = await fetch(`${base}${path}`, { headers: { Authorization: `Bearer ${t}` }, signal: AbortSignal.timeout(8000) });
  } catch {
    throw new AgentsError(0);
  }
  if (!res.ok) throw new AgentsError(res.status);
  return res.json() as Promise<T>;
}
/** The person's agents of one Data workspace (an agent belongs to one, or to none). */
export const listAgents = async (base: string, workspace: string) =>
  (await agentsGet<{ items: Agent[] }>(base, `/api/v1/agents?data_workspace=${encodeURIComponent(workspace)}`)).items;

/** A new conversation of the person's: the agents server takes a message only into a thread that exists. */
export async function newThread(base: string): Promise<string> {
  const t = await token();
  if (!t) throw new Error("Sign in to continue.");
  const res = await fetch(`${base}/api/v1/threads`, {
    method: "POST",
    headers: { Authorization: `Bearer ${t}`, "Content-Type": "application/json" },
    body: "{}",
    signal: AbortSignal.timeout(8000),
  }).catch(() => {
    throw new AgentsError(0);
  });
  if (!res.ok) throw new AgentsError(res.status);
  return ((await res.json()) as { id: string }).id;
}
export const listAgentRuns = async (base: string, thread: string) => (await agentsGet<{ items: AgentRun[] }>(base, `/api/v1/threads/${encodeURIComponent(thread)}/runs`)).items;

import { useEffect, useState, type ReactNode } from "react";
import { Bot } from "lucide-react";
import { Button, Page, PageEmpty, Tabs, TabsContent, TabsList, TabsTrigger, toast } from "@/design";
import * as api from "@/api";
import { agentsUrl, AgentsError, listAgents, listAgentRuns, type Agent, type AgentRun, type AgentTrigger } from "@/agents";
import { go } from "@/route";
import * as mock from "@/mocks/agents";

type Load<T> = { loading: boolean; data?: T; error?: unknown };
type Run = AgentRun & { agent: string };
function useData<T>(load: () => Promise<T>, key: string): Load<T> {
  const [state, setState] = useState<Load<T>>({ loading: true });
  useEffect(() => {
    let live = true;
    setState({ loading: true });
    load().then((data) => { if (live) setState({ loading: false, data }); }, (error: unknown) => { if (live) setState({ loading: false, error }); });
    return () => { live = false; };
  }, [key]);
  return state;
}
function State<T>({ value, empty, children }: { value: Load<T[]>; empty: string; children: (items: T[]) => ReactNode }) {
  if (value.loading) return <p className="text-sm text-muted">Loading…</p>;
  if (value.error) return <p role="alert" className="text-sm text-muted">{(value.error instanceof AgentsError || value.error instanceof api.ApiError) && value.error.status === 404 ? "You can't see this." : "Could not load this information. Try again later."}</p>;
  if (!value.data?.length) return <p className="text-sm text-muted">{empty}</p>;
  return <>{children(value.data)}</>;
}
function Rows({ children }: { children: ReactNode }) { return <div className="divide-y divide-border rounded-lg border border-border">{children}</div>; }
function Row({ children }: { children: ReactNode }) { return <div className="flex flex-wrap items-center justify-between gap-3 p-3 text-sm">{children}</div>; }

export function Agents({ ws, id }: { ws: string; id: string | null }) {
  const mocked = new URLSearchParams(location.search).get("mock") === "1";
  const base = agentsUrl;
  const connected = mocked || !!base;
  const people = useData<Agent[]>(async () => mocked ? mock.agents : base ? (await listAgents(base)).filter((agent) => agent.workspace_id === ws) : [], `${mocked}-${base}-${ws}`);
  const tools = useData<api.FunctionTool[]>(async () => mocked ? mock.tools : base ? api.functionTools(ws) : [], `${mocked}-${ws}-tools`);
  // Trigger lists are tenant-wide and the webhook list currently returns secrets.
  // Do not fetch them into the browser until the API is workspace-scoped and redacted.
  const triggers = useData<AgentTrigger[]>(async () => {
    if (mocked) return mock.triggers;
    throw new Error("Trigger listing is unavailable until the Agents API is workspace-scoped.");
  }, `${mocked}-${base}-triggers`);
  const runs = useData<Run[]>(async () => {
    if (mocked) return mock.runs.map((run) => ({ ...run, agent: mock.agents[0].name }));
    if (!base) return [];
    const agents = (await listAgents(base)).filter((agent) => agent.workspace_id === ws);
    const groups = await Promise.all(agents.filter((a) => a.thread_id).map(async (a) => {
      const items = await listAgentRuns(base, a.thread_id!);
      return items.map((run) => ({ ...run, agent: a.name }));
    }));
    return groups.flat();
  }, `${mocked}-${base}-${ws}-runs`);
  if (!connected) return <Page title="Agents"><PageEmpty icon={Bot} title="Loamz Agents is not connected">Set VITE_AGENTS_URL to your Loamz Agents server address and rebuild the console to connect it.</PageEmpty></Page>;
  const selected = people.data?.find((a) => a.id === id);
  const chatUrl = import.meta.env.VITE_CHAT_URL as string | undefined;
  const mcp = `${location.origin}/api/v1/workspaces/${encodeURIComponent(ws)}/mcp`;
  const runRows = (items: Run[]) => <Rows>{items.map((run) => <Row key={`${run.agent}-${run.run_id}`}><span>{run.agent}</span><span>{run.status} · {run.duration_ms == null ? "Duration unavailable" : `${(run.duration_ms / 1000).toFixed(1)} s`}</span><span className="text-muted">Trace unavailable</span></Row>)}</Rows>;
  if (id) return <Page title={selected?.name ?? "Agent"}><div className="flex flex-col gap-4"><Button variant="secondary" onClick={() => go({ screen: "agents", ws, id: null })}>Back to agents</Button>{people.loading ? <p>Loading…</p> : people.error ? <p role="alert">Could not load this agent.</p> : !selected ? <p>You can't see this agent.</p> : <><p className="text-sm text-muted">{selected.role}</p><h2 className="text-base font-semibold">Tools</h2>{selected.allowed_tools?.length ? <Rows>{selected.allowed_tools.map((tool) => <Row key={tool}>{tool}</Row>)}</Rows> : <p className="text-sm text-muted">No tool list available.</p>}<h2 className="text-base font-semibold">Recent runs</h2><State value={{ ...runs, data: runs.data?.filter((r) => r.agent === selected.name) }} empty="No runs yet.">{runRows}</State>{chatUrl && <a className="text-sm text-accent underline" href={chatUrl} target="_blank" rel="noreferrer">Chat in Loamz Chat</a>}</>}</div></Page>;
  return <Page title="Agents"><Tabs defaultValue="agents"><TabsList><TabsTrigger value="agents">Agents</TabsTrigger><TabsTrigger value="tools">Tools</TabsTrigger><TabsTrigger value="triggers">Triggers</TabsTrigger><TabsTrigger value="runs">Runs</TabsTrigger></TabsList>
    <TabsContent value="agents"><State value={people} empty="No agents yet.">{(items) => <Rows>{items.map((agent) => <Row key={agent.id}><div><Button variant="ghost" onClick={() => go({ screen: "agents", ws, id: agent.id })}>{agent.name}</Button><p className="text-muted">{agent.role}</p></div><span>{agent.allowed_tools ? `${agent.allowed_tools.length} ${agent.allowed_tools.length === 1 ? "tool" : "tools"}` : "Tool count unavailable"} · {agent.last_active ? `Last active ${new Date(agent.last_active).toLocaleString()}` : "No recent activity"}</span></Row>)}</Rows>}</State></TabsContent>
    <TabsContent value="tools"><div className="flex flex-col gap-4"><div><p className="font-medium">Data MCP server</p><p className="break-all text-sm text-muted">{mcp}</p><Button variant="secondary" onClick={() => { void navigator.clipboard.writeText(mcp).then(() => toast.success("Address copied"), () => toast.error("Could not copy address")); }}>Copy address</Button><p className="text-sm text-muted">Add this address as a streamable HTTP MCP server in Claude, Cursor or Loamz Agents and sign in as yourself.</p></div><State value={tools} empty="No executable functions are available.">{(items) => <Rows>{items.map((tool) => <Row key={tool.name}><div className="min-w-0"><p className="font-medium">{tool.name}</p><p className="text-muted">{tool.description}</p><pre className="overflow-x-auto text-xs">{JSON.stringify(tool.input_schema, null, 2)}</pre></div></Row>)}</Rows>}</State></div></TabsContent>
    <TabsContent value="triggers">{!mocked ? <p className="text-sm text-muted">Triggers are unavailable until Loamz Agents supports workspace-scoped, secret-free listing.</p> : <State value={triggers} empty="No triggers yet.">{(items) => <Rows>{items.map((item) => <Row key={`${item.kind}-${item.name}`}><div><p className="font-medium">{item.name}</p><p className="text-muted">{item.kind} · {item.schedule ?? item.event_type ?? item.target_name}</p></div><Button variant="secondary" disabled title="Manual trigger execution is not available in the Agents API yet">Run now</Button></Row>)}</Rows>}</State>}</TabsContent>
    <TabsContent value="runs"><State value={runs} empty="No recent runs available.">{runRows}</State></TabsContent>
  </Tabs></Page>;
}

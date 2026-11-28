import { useEffect, useState, type ReactNode } from "react";
import { ArrowLeft, Bot, Copy, Pencil, Plus, Trash2 } from "lucide-react";
import {
  Badge,
  Button,
  Dialog,
  DialogContent,
  DialogFooter,
  Input,
  Page,
  PageEmpty,
  Tabs,
  TabsContent,
  TabsList,
  TabsTrigger,
  Textarea,
  confirmAction,
  toast,
} from "@/design";
import * as api from "@/api";
import {
  agentsUrl,
  AgentsError,
  createAgent,
  deleteAgent,
  listAgentRuns,
  listAgents,
  updateAgent,
  type Agent,
  type AgentRun,
} from "@/agents";
import { Ask } from "@/components/Ask";
import { go } from "@/route";

type Load<T> = { loading: boolean; data?: T; error?: unknown };
type Run = AgentRun & { agent: string };

function useData<T>(load: () => Promise<T>, key: string): Load<T> {
  const [state, setState] = useState<Load<T>>({ loading: true });
  useEffect(() => {
    let live = true;
    setState({ loading: true });
    load().then(
      (data) => {
        if (live) setState({ loading: false, data });
      },
      (error: unknown) => {
        if (live) setState({ loading: false, error });
      },
    );
    return () => {
      live = false;
    };
  }, [key]);
  return state;
}

function errorMessage(error: unknown): string {
  if (error instanceof AgentsError || error instanceof api.ApiError) {
    if (error.status === 404) return "You can't see this.";
    return error.message;
  }
  if (error instanceof Error && error.message) return error.message;
  return "Could not load this information. Try again later.";
}

function State<T>({ value, empty, children }: { value: Load<T[]>; empty: ReactNode; children: (items: T[]) => ReactNode }) {
  if (value.loading) return <p className="text-sm text-muted">Loading…</p>;
  if (value.error) return <p role="alert" className="text-sm text-danger">{errorMessage(value.error)}</p>;
  if (!value.data?.length) return <>{empty}</>;
  return <>{children(value.data)}</>;
}

function Rows({ children }: { children: ReactNode }) {
  return <div className="divide-y divide-border rounded-lg border border-border bg-card">{children}</div>;
}

function Row({ children }: { children: ReactNode }) {
  return <div className="flex flex-wrap items-center justify-between gap-3 p-3 text-sm">{children}</div>;
}

export function Agents({ ws, id }: { ws: string; id: string | null }) {
  const base = agentsUrl;
  const [nonce, setNonce] = useState(0);
  const reload = () => setNonce((n) => n + 1);

  const people = useData<Agent[]>(async () => (base ? await listAgents(base, ws) : []), `${base}-${ws}-${nonce}`);
  const tools = useData<api.FunctionTool[]>(async () => (base ? api.functionTools(ws) : []), `${ws}-tools`);
  const catalogs = useData<string[]>(
    async () => (base ? (await api.list(ws)).filter((s) => s.kind === "catalog").map((s) => s.name) : []),
    `${ws}-catalogs`,
  );
  const runs = useData<Run[]>(async () => {
    if (!base) return [];
    const agents = await listAgents(base, ws);
    const groups = await Promise.all(
      agents
        .filter((a) => a.thread_id)
        .map(async (a) => {
          const items = await listAgentRuns(base, a.thread_id!);
          return items.map((run) => ({ ...run, agent: a.name }));
        }),
    );
    return groups.flat();
  }, `${base}-${ws}-runs-${nonce}`);

  const [editing, setEditing] = useState<Agent | "new" | null>(null);
  const [name, setName] = useState("");
  const [role, setRole] = useState("");
  const [instructions, setInstructions] = useState("");
  const [model, setModel] = useState("");
  const [saving, setSaving] = useState(false);
  const [formError, setFormError] = useState("");

  if (!base) {
    return (
      <Page title="Agents">
        <PageEmpty icon={Bot} title="Loamz Agents is not available yet">
          Start the Loamz Agents server or set VITE_AGENTS_URL and restart the console to connect it.
        </PageEmpty>
      </Page>
    );
  }

  const openCreate = () => {
    setEditing("new");
    setName("");
    setRole("");
    setInstructions("");
    setModel("");
    setFormError("");
  };

  const openEdit = (agent: Agent) => {
    setEditing(agent);
    setName(agent.name);
    setRole(agent.role ?? "");
    setInstructions(agent.instructions ?? "");
    setModel(agent.model ?? "");
    setFormError("");
  };

  const saveAgent = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!editing || !name.trim()) return;
    setSaving(true);
    setFormError("");
    try {
      const trimmedModel = model.trim();
      if (editing === "new") {
        await createAgent(base, {
          name: name.trim(),
          role: role.trim(),
          instructions: instructions.trim(),
          model: trimmedModel || null,
          data_workspace: ws,
        });
        toast.success("Agent created", name.trim());
      } else {
        await updateAgent(base, editing.id, {
          name: name.trim(),
          role: role.trim(),
          instructions: instructions.trim(),
          ...(trimmedModel ? { model: trimmedModel } : editing.model ? { model: null, default_model: true } : {}),
        });
        toast.success("Agent updated", name.trim());
      }
      setEditing(null);
      reload();
    } catch (err) {
      const msg = errorMessage(err);
      setFormError(msg);
      toast.error("Could not save agent", msg);
    } finally {
      setSaving(false);
    }
  };

  const removeAgent = async (agent: Agent) => {
    const ok = await confirmAction({
      title: `Delete ${agent.name}?`,
      description: "This removes the agent and its conversation.",
      confirmLabel: "Delete",
      danger: true,
    });
    if (!ok) return;
    try {
      await deleteAgent(base, agent.id);
      toast.success("Agent deleted", agent.name);
      if (id === agent.id) go({ screen: "agents", ws, id: null });
      reload();
    } catch (err) {
      toast.error("Could not delete agent", errorMessage(err));
    }
  };

  const selected = people.data?.find((a) => a.id === id);
  const mcp = `${location.origin}/api/v1/workspaces/${encodeURIComponent(ws)}/mcp`;
  const runRows = (items: Run[]) => (
    <Rows>
      {items.map((run) => (
        <Row key={`${run.agent}-${run.run_id}`}>
          <span className="font-medium">{run.agent}</span>
          <span>
            {run.status} · {run.duration_ms == null ? "Duration unavailable" : `${(run.duration_ms / 1000).toFixed(1)} s`}
          </span>
          <span className="text-muted">Traces come later</span>
        </Row>
      ))}
    </Rows>
  );

  const dialog = (
    <Dialog open={editing !== null} onOpenChange={(o) => !o && setEditing(null)}>
      <DialogContent
        title={editing === "new" ? "Create agent" : `Edit ${editing?.name ?? "agent"}`}
        description="Agents in this workspace read only this workspace's data."
      >
        <form className="mt-4 flex flex-col gap-3" onSubmit={(e) => void saveAgent(e)}>
          <label className="flex flex-col gap-1 text-xs font-medium">
            Name
            <Input aria-label="Agent name" placeholder="Analyst" value={name} onChange={(e) => setName(e.target.value)} required />
          </label>
          <label className="flex flex-col gap-1 text-xs font-medium">
            Role
            <Input aria-label="Agent role" placeholder="Answers questions on workspace tables" value={role} onChange={(e) => setRole(e.target.value)} />
          </label>
          <label className="flex flex-col gap-1 text-xs font-medium">
            Instructions
            <Textarea
              aria-label="Agent instructions"
              placeholder="Explain findings clearly and cite tables you queried."
              rows={4}
              value={instructions}
              onChange={(e) => setInstructions(e.target.value)}
            />
          </label>
          <label className="flex flex-col gap-1 text-xs font-medium">
            Model
            <Input
              aria-label="Agent model"
              placeholder="Default model (or provider/model)"
              value={model}
              onChange={(e) => setModel(e.target.value)}
            />
          </label>
          {formError && (
            <p role="alert" className="text-xs text-danger">
              {formError}
            </p>
          )}
          <DialogFooter>
            <Button type="button" variant="ghost" onClick={() => setEditing(null)}>
              Cancel
            </Button>
            <Button type="submit" variant="primary" disabled={saving || !name.trim()}>
              {saving ? "Saving…" : editing === "new" ? "Create agent" : "Save changes"}
            </Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  );

  if (id) {
    return (
      <Page
        title={selected?.name ?? "Agent"}
        actions={
          selected ? (
            <div className="flex items-center gap-2">
              <Button variant="secondary" size="sm" onClick={() => openEdit(selected)}>
                <Pencil /> Edit
              </Button>
              <Button variant="danger" size="sm" onClick={() => void removeAgent(selected)}>
                <Trash2 /> Delete
              </Button>
            </div>
          ) : undefined
        }
      >
        <div className="flex flex-col gap-6">
          <div>
            <Button variant="secondary" size="sm" onClick={() => go({ screen: "agents", ws, id: null })}>
              <ArrowLeft /> Back to agents
            </Button>
          </div>
          {people.loading ? (
            <p className="text-sm text-muted">Loading…</p>
          ) : people.error ? (
            <p role="alert" className="text-sm text-danger">
              {errorMessage(people.error)}
            </p>
          ) : !selected ? (
            <PageEmpty icon={Bot} title="Agent not found">
              You can't see this agent, or it was deleted.
            </PageEmpty>
          ) : (
            <>
              <div className="rounded-lg border border-border bg-card p-4 text-sm">
                <div className="flex flex-wrap items-center gap-2">
                  <Badge>{selected.model || "Default model"}</Badge>
                  {selected.last_active && (
                    <span className="text-xs text-muted">Last active {new Date(selected.last_active).toLocaleString()}</span>
                  )}
                </div>
                {selected.role && <p className="mt-2 font-medium">{selected.role}</p>}
                {selected.instructions && <p className="mt-1 whitespace-pre-wrap text-muted">{selected.instructions}</p>}
              </div>

              <div className="flex flex-col gap-2">
                <h2 className="text-sm font-semibold">Conversation</h2>
                <Ask
                  base={base}
                  ws={ws}
                  catalogs={catalogs.data ?? []}
                  agentId={selected.id}
                  initialThreadId={selected.thread_id}
                />
              </div>

              <div className="flex flex-col gap-2">
                <h2 className="text-sm font-semibold">Recent runs</h2>
                <p className="text-xs text-muted">Traces come later.</p>
                <State
                  value={{ ...runs, data: runs.data?.filter((r) => r.agent === selected.name) }}
                  empty={<p className="text-sm text-muted">No runs yet.</p>}
                >
                  {runRows}
                </State>
              </div>
            </>
          )}
        </div>
        {dialog}
      </Page>
    );
  }

  return (
    <Page
      title="Agents"
      actions={
        <Button variant="primary" onClick={openCreate}>
          <Plus /> Create agent
        </Button>
      }
    >
      <Tabs defaultValue="agents">
        <TabsList>
          <TabsTrigger value="agents">Agents</TabsTrigger>
          <TabsTrigger value="tools">Tools</TabsTrigger>
          <TabsTrigger value="runs">Runs</TabsTrigger>
        </TabsList>
        <TabsContent value="agents" className="mt-4">
          <State
            value={people}
            empty={
              <PageEmpty
                icon={Bot}
                title="No agents in this workspace yet"
                action={
                  <Button variant="primary" onClick={openCreate}>
                    <Plus /> Create agent
                  </Button>
                }
              >
                Create an agent to chat with this workspace's data and tools.
              </PageEmpty>
            }
          >
            {(items) => (
              <Rows>
                {items.map((agent) => (
                  <Row key={agent.id}>
                    <div className="min-w-0 flex-1">
                      <Button variant="ghost" size="sm" onClick={() => go({ screen: "agents", ws, id: agent.id })}>
                        {agent.name}
                      </Button>
                      {agent.role && <p className="mt-0.5 px-2 text-xs text-muted">{agent.role}</p>}
                    </div>
                    <div className="flex flex-wrap items-center gap-2 text-xs text-muted">
                      <Badge>{agent.model || "Default model"}</Badge>
                      <span>{agent.last_active ? `Last active ${new Date(agent.last_active).toLocaleString()}` : "No recent activity"}</span>
                      <Button variant="secondary" size="sm" onClick={() => openEdit(agent)}>
                        <Pencil /> Edit
                      </Button>
                      <Button variant="danger" size="sm" onClick={() => void removeAgent(agent)}>
                        <Trash2 /> Delete
                      </Button>
                    </div>
                  </Row>
                ))}
              </Rows>
            )}
          </State>
        </TabsContent>
        <TabsContent value="tools" className="mt-4">
          <div className="flex flex-col gap-4">
            <div className="rounded-lg border border-border bg-card p-4">
              <p className="text-sm font-medium">Data MCP server</p>
              <p className="mt-1 break-all font-mono text-xs text-muted">{mcp}</p>
              <div className="mt-3 flex flex-wrap gap-2">
                <Button
                  variant="secondary"
                  size="sm"
                  onClick={() => {
                    void navigator.clipboard.writeText(mcp).then(
                      () => toast.success("Address copied"),
                      () => toast.error("Could not copy address"),
                    );
                  }}
                >
                  <Copy /> Copy address
                </Button>
                <Button
                  variant="secondary"
                  size="sm"
                  onClick={() => go({ screen: "mlflow-view", ws, to: "mcp-registry" })}
                >
                  Open MCP registry
                </Button>
                <Button
                  variant="secondary"
                  size="sm"
                  onClick={() => go({ screen: "mlflow-view", ws, to: "skills" })}
                >
                  Open Skills registry
                </Button>
              </div>
              <p className="mt-2 text-xs text-muted">
                Add this address as a streamable HTTP MCP server in Claude, Cursor, or Loamz Agents and sign in as yourself.
              </p>
            </div>
            <div className="flex flex-col gap-2">
              <h2 className="text-sm font-semibold">Callable functions</h2>
              <State value={tools} empty={<p className="text-sm text-muted">No executable functions are available.</p>}>
                {(items) => (
                  <Rows>
                    {items.map((tool) => (
                      <Row key={tool.name}>
                        <div className="min-w-0 flex-1">
                          <p className="font-medium">{tool.name}</p>
                          <p className="text-xs text-muted">{tool.description}</p>
                          <pre className="mt-1 overflow-x-auto text-xs text-muted">{JSON.stringify(tool.input_schema, null, 2)}</pre>
                        </div>
                      </Row>
                    ))}
                  </Rows>
                )}
              </State>
            </div>
          </div>
        </TabsContent>
        <TabsContent value="runs" className="mt-4">
          <div className="flex flex-col gap-2">
            <p className="text-xs text-muted">Traces come later.</p>
            <State value={runs} empty={<p className="text-sm text-muted">No recent runs available.</p>}>
              {runRows}
            </State>
          </div>
        </TabsContent>
      </Tabs>
      {dialog}
    </Page>
  );
}

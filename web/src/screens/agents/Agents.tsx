import { useEffect, useMemo, useState, type ReactNode } from "react";
import { ArrowLeft, Bot, Copy, FileText, Layers, MessageSquare, Pencil, Pin, PinOff, Plus, Search, Sparkles, Trash2 } from "lucide-react";
import {
  Badge,
  Button,
  Dialog,
  DialogContent,
  DialogFooter,
  Input,
  Page,
  PageEmpty,
  Segmented,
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
  draftAgent,
  listAgentRuns,
  listAgents,
  listLooks,
  listMarketplace,
  pinAgent,
  unpinAgent,
  updateAgent,
  type Agent,
  type AgentRun,
  type Look,
  type LookCatalog,
  type MarketplaceListing,
} from "@/agents";
import { AgentDataAccess } from "@/components/AgentDataAccess";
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

function formatRelativeTime(iso?: string | null): string {
  if (!iso) return "No activity yet";
  const diffMs = Date.now() - new Date(iso).getTime();
  if (Number.isNaN(diffMs) || diffMs < 0) return "Just now";
  const mins = Math.floor(diffMs / 60000);
  if (mins < 1) return "Just now";
  if (mins < 60) return `${mins}m ago`;
  const hrs = Math.floor(mins / 60);
  if (hrs < 24) return `${hrs}h ago`;
  const days = Math.floor(hrs / 24);
  if (days < 30) return `${days}d ago`;
  return new Date(iso).toLocaleDateString();
}

function abilityCount(agent: Agent): number {
  const abilities = agent.abilities?.length ?? 0;
  const tools = agent.allowed_tools?.length ?? 0;
  return abilities + tools;
}

function AgentAvatar({ agent, looks }: { agent: Agent; looks?: LookCatalog }) {
  if (agent.avatar) {
    return <img src={agent.avatar} alt={agent.name} className="size-9 shrink-0 rounded-lg border border-border object-cover" />;
  }
  const iconDef = agent.look ? looks?.icons.find((i) => i.id === agent.look?.icon) : undefined;
  const colorDef = agent.look ? looks?.colors.find((c) => c.id === agent.look?.color) : undefined;
  if (iconDef) {
    const tone = colorDef?.tone ?? "#64748b";
    return (
      <span
        className="flex size-9 shrink-0 items-center justify-center rounded-lg border border-border"
        style={{ backgroundColor: `${tone}18`, color: tone }}
        aria-hidden
      >
        <svg
          viewBox="0 0 24 24"
          fill="none"
          stroke="currentColor"
          strokeWidth={2}
          strokeLinecap="round"
          strokeLinejoin="round"
          className="size-4"
          dangerouslySetInnerHTML={{ __html: iconDef.svg }}
        />
      </span>
    );
  }
  return (
    <span
      className="flex size-9 shrink-0 items-center justify-center rounded-lg border border-border bg-card-hover text-sm font-semibold text-foreground"
      aria-hidden
    >
      {agent.name.slice(0, 1).toUpperCase() || "A"}
    </span>
  );
}

export function Agents({ ws, id }: { ws: string; id: string | null }) {
  const base = agentsUrl;
  const [nonce, setNonce] = useState(0);
  const reload = () => setNonce((n) => n + 1);

  const people = useData<Agent[]>(async () => (base ? await listAgents(base, ws) : []), `${base}-${ws}-${nonce}`);
  const looks = useData<LookCatalog | undefined>(async () => (base ? await listLooks(base).catch(() => undefined) : undefined), `${base}-looks`);
  const templates = useData<MarketplaceListing[]>(
    async () => (base ? await listMarketplace(base, "agent").catch(() => []) : []),
    `${base}-agent-templates`,
  );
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

  const [search, setSearch] = useState("");
  const [filter, setFilter] = useState<"all" | "pinned">("all");
  const [editing, setEditing] = useState<Agent | "new" | null>(null);
  const [name, setName] = useState("");
  const [role, setRole] = useState("");
  const [instructions, setInstructions] = useState("");
  const [model, setModel] = useState("");
  const [abilities, setAbilities] = useState<string[]>([]);
  const [dataCatalogs, setDataCatalogs] = useState<string[]>([]);
  const [look, setLook] = useState<Look | null>(null);
  const [draftMissing, setDraftMissing] = useState<string[]>([]);
  const [saving, setSaving] = useState(false);
  const [formError, setFormError] = useState("");

  const [describeOpen, setDescribeOpen] = useState(false);
  const [describePrompt, setDescribePrompt] = useState("");
  const [drafting, setDrafting] = useState(false);
  const [draftError, setDraftError] = useState("");
  const [templateOpen, setTemplateOpen] = useState(false);

  // Every hook comes before the returns below: the detail view must call the same ones as the list.
  const allAgents = people.data ?? [];
  const visibleAgents = useMemo(() => {
    const q = search.trim().toLowerCase();
    return [...allAgents]
      .filter((a) => {
        if (filter === "pinned" && !a.pinned_at) return false;
        if (!q) return true;
        return (
          a.name.toLowerCase().includes(q) ||
          (a.role ?? "").toLowerCase().includes(q) ||
          (a.model ?? "").toLowerCase().includes(q)
        );
      })
      .sort((a, b) => {
        if (Boolean(a.pinned_at) !== Boolean(b.pinned_at)) return a.pinned_at ? -1 : 1;
        const at = a.last_active ? new Date(a.last_active).getTime() : 0;
        const bt = b.last_active ? new Date(b.last_active).getTime() : 0;
        return bt - at || a.name.localeCompare(b.name);
      });
  }, [allAgents, filter, search]);

  if (!base) {
    return (
      <Page title="Agents">
        <PageEmpty icon={Bot} title="Loamz Agents is not available yet">
          Start the Loamz Agents server or set VITE_AGENTS_URL and restart the console to connect it.
        </PageEmpty>
      </Page>
    );
  }

  const openCreate = (prefill?: { name?: string; role?: string; instructions?: string; abilities?: string[]; missing?: string[] }) => {
    setEditing("new");
    setName(prefill?.name ?? "");
    setRole(prefill?.role ?? "");
    setInstructions(prefill?.instructions ?? "");
    setModel("");
    setAbilities(prefill?.abilities ?? []);
    setDataCatalogs([]);
    setLook(null);
    setDraftMissing(prefill?.missing ?? []);
    setFormError("");
  };

  const openEdit = (agent: Agent) => {
    setEditing(agent);
    setName(agent.name);
    setRole(agent.role ?? "");
    setInstructions(agent.instructions ?? "");
    setModel(agent.model ?? "");
    setAbilities(agent.abilities ?? []);
    setDataCatalogs(agent.data_catalogs ?? []);
    setLook(agent.look ?? null);
    setDraftMissing([]);
    setFormError("");
  };

  const runDescribeDraft = async (e: React.FormEvent) => {
    e.preventDefault();
    const prompt = describePrompt.trim();
    if (prompt.length < 3) {
      setDraftError("Describe what the agent should do in a short sentence.");
      return;
    }
    setDrafting(true);
    setDraftError("");
    try {
      const draft = await draftAgent(base, prompt);
      setDescribeOpen(false);
      setDescribePrompt("");
      openCreate({
        name: draft.name,
        role: draft.role,
        instructions: draft.instructions,
        abilities: draft.abilities,
        missing: draft.missing,
      });
    } catch (err) {
      setDraftError(errorMessage(err));
    } finally {
      setDrafting(false);
    }
  };

  const togglePin = async (agent: Agent) => {
    try {
      if (agent.pinned_at) {
        await unpinAgent(base, agent.id);
        toast.success("Unpinned", agent.name);
      } else {
        await pinAgent(base, agent.id);
        toast.success("Pinned", agent.name);
      }
      reload();
    } catch (err) {
      toast.error("Could not update pin", errorMessage(err));
    }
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
          data_catalogs: dataCatalogs,
          ...(abilities.length ? { abilities } : {}),
          ...(look ? { look } : {}),
        });
        toast.success("Agent created", name.trim());
      } else {
        await updateAgent(base, editing.id, {
          name: name.trim(),
          role: role.trim(),
          instructions: instructions.trim(),
          data_catalogs: dataCatalogs,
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
          {draftMissing.length > 0 && (
            <div className="rounded-lg border border-border bg-card-hover px-3 py-2 text-xs text-muted">
              Not available yet: {draftMissing.join(", ")}
            </div>
          )}
          {formError && (
            <p role="alert" className="text-xs text-danger">
              {formError}
            </p>
          )}
          <AgentDataAccess ws={ws} chosen={dataCatalogs} onChange={setDataCatalogs} />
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

  const describeDialog = (
    <Dialog open={describeOpen} onOpenChange={setDescribeOpen}>
      <DialogContent
        title="Describe your agent"
        description="Say what it should do in a sentence. We draft the name, role, instructions, and abilities for you to review."
      >
        <form className="mt-4 flex flex-col gap-3" onSubmit={(e) => void runDescribeDraft(e)}>
          <Textarea
            aria-label="Agent description"
            placeholder="Example: Summarize failed pipeline runs each morning and suggest fixes."
            rows={4}
            value={describePrompt}
            onChange={(e) => setDescribePrompt(e.target.value)}
            required
          />
          {draftError && (
            <p role="alert" className="text-xs text-danger">
              {draftError}
            </p>
          )}
          <DialogFooter>
            <Button type="button" variant="ghost" onClick={() => setDescribeOpen(false)}>
              Cancel
            </Button>
            <Button type="submit" variant="primary" disabled={drafting || describePrompt.trim().length < 3}>
              <Sparkles className="size-4" />
              {drafting ? "Drafting…" : "Draft agent"}
            </Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  );

  const templateDialog = (
    <Dialog open={templateOpen} onOpenChange={setTemplateOpen}>
      <DialogContent
        title="Start from a template"
        description="Choose a starter agent from the catalog, then adjust its details before creating."
      >
        <div className="mt-4 flex max-h-80 flex-col gap-2 overflow-y-auto">
          {templates.loading ? (
            <p className="text-sm text-muted">Loading templates…</p>
          ) : !templates.data?.length ? (
            <p className="text-sm text-muted">No agent templates are available yet.</p>
          ) : (
            templates.data.map((tpl) => (
              <button
                key={tpl.id}
                type="button"
                onClick={() => {
                  setTemplateOpen(false);
                  openCreate({
                    name: tpl.agent_name || tpl.name,
                    role: tpl.role || tpl.tagline,
                    instructions: tpl.instructions || tpl.description,
                  });
                }}
                className="flex w-full cursor-pointer flex-col gap-1 rounded-lg border border-border bg-card p-3 text-left transition-colors hover:border-border-hover hover:bg-card-hover"
              >
                <div className="flex items-center justify-between gap-2">
                  <span className="text-sm font-medium text-foreground">{tpl.name}</span>
                  <Badge>{tpl.category}</Badge>
                </div>
                <p className="text-xs text-muted">{tpl.tagline}</p>
              </button>
            ))
          )}
        </div>
        <DialogFooter>
          <Button type="button" variant="ghost" onClick={() => setTemplateOpen(false)}>
            Cancel
          </Button>
        </DialogFooter>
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

  const pinnedCount = allAgents.filter((a) => Boolean(a.pinned_at)).length;

  return (
    <Page
      title="Agents"
      subtitle="Assistants scoped to this workspace's data and tools."
      actions={
        <div className="flex flex-wrap items-center gap-2">
          <Button variant="secondary" onClick={() => { setDraftError(""); setDescribeOpen(true); }}>
            <Sparkles className="size-4" /> Describe it
          </Button>
          <Button variant="secondary" onClick={() => setTemplateOpen(true)}>
            <Layers className="size-4" /> From template
          </Button>
          <Button variant="primary" onClick={() => openCreate()}>
            <Plus className="size-4" /> Blank
          </Button>
        </div>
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
                  <div className="flex flex-wrap items-center justify-center gap-2">
                    <Button variant="primary" onClick={() => { setDraftError(""); setDescribeOpen(true); }}>
                      <Sparkles className="size-4" /> Describe it
                    </Button>
                    <Button variant="secondary" onClick={() => setTemplateOpen(true)}>
                      <Layers className="size-4" /> From template
                    </Button>
                    <Button variant="secondary" onClick={() => openCreate()}>
                      <FileText className="size-4" /> Blank
                    </Button>
                  </div>
                }
              >
                Start by describing what you need, picking a template, or creating a blank agent.
              </PageEmpty>
            }
          >
            {() => (
              <div className="flex flex-col gap-4">
                <div className="flex flex-wrap items-center justify-between gap-3">
                  <div className="relative min-w-[14rem] max-w-sm flex-1">
                    <Search className="pointer-events-none absolute left-2.5 top-1/2 size-4 -translate-y-1/2 text-muted" aria-hidden />
                    <Input
                      aria-label="Search agents"
                      placeholder="Search agents by name or role…"
                      className="pl-9"
                      value={search}
                      onChange={(e) => setSearch(e.target.value)}
                    />
                  </div>
                  <Segmented
                    label="Filter agents"
                    value={filter}
                    onChange={(v) => setFilter(v as "all" | "pinned")}
                    options={[
                      { value: "all", label: `All (${allAgents.length})` },
                      { value: "pinned", label: `Pinned (${pinnedCount})` },
                    ]}
                  />
                </div>

                {visibleAgents.length === 0 ? (
                  <div className="rounded-xl border border-border bg-card px-4 py-8 text-center text-sm text-muted">
                    No agents match your current filter.
                  </div>
                ) : (
                  <div className="grid gap-3 sm:grid-cols-2 xl:grid-cols-3">
                    {visibleAgents.map((agent) => {
                      const count = abilityCount(agent);
                      const isPinned = Boolean(agent.pinned_at);
                      return (
                        <div
                          key={agent.id}
                          className="flex flex-col justify-between gap-3 rounded-xl border border-border bg-card p-4 transition-colors hover:border-border-hover"
                        >
                          <div className="flex items-start justify-between gap-3">
                            <button
                              type="button"
                              onClick={() => go({ screen: "agents", ws, id: agent.id })}
                              className="flex min-w-0 flex-1 cursor-pointer items-start gap-3 text-left focus-visible:outline-2 focus-visible:outline-accent"
                            >
                              <AgentAvatar agent={agent} looks={looks.data} />
                              <div className="min-w-0 flex-1">
                                <p className="truncate text-sm font-semibold text-foreground">{agent.name}</p>
                                <p className="mt-0.5 line-clamp-2 text-xs text-muted">
                                  {agent.role || "No role description yet"}
                                </p>
                              </div>
                            </button>
                            <Button
                              variant="ghost"
                              size="icon"
                              aria-label={isPinned ? `Unpin ${agent.name}` : `Pin ${agent.name}`}
                              title={isPinned ? "Unpin agent" : "Pin agent"}
                              onClick={() => void togglePin(agent)}
                              className={isPinned ? "text-foreground" : "text-muted"}
                            >
                              {isPinned ? <PinOff className="size-4" /> : <Pin className="size-4" />}
                            </Button>
                          </div>

                          <div className="flex flex-wrap items-center gap-2 text-xs text-muted">
                            <Badge>{agent.model || "Default model"}</Badge>
                            <span>{count === 1 ? "1 ability" : `${count} abilities`}</span>
                            <span aria-hidden>·</span>
                            <span>{formatRelativeTime(agent.last_active)}</span>
                          </div>

                          <div className="flex items-center justify-between gap-2 border-t border-border pt-2.5">
                            <Button
                              variant="secondary"
                              size="sm"
                              onClick={() => go({ screen: "agents", ws, id: agent.id })}
                            >
                              <MessageSquare className="size-4" /> Open
                            </Button>
                            <div className="flex items-center gap-1">
                              <Button
                                variant="ghost"
                                size="sm"
                                aria-label={`Edit ${agent.name}`}
                                onClick={() => openEdit(agent)}
                              >
                                <Pencil className="size-4" /> Edit
                              </Button>
                              <Button
                                variant="ghost"
                                size="sm"
                                aria-label={`Delete ${agent.name}`}
                                onClick={() => void removeAgent(agent)}
                                className="text-danger hover:text-danger"
                              >
                                <Trash2 className="size-4" /> Delete
                              </Button>
                            </div>
                          </div>
                        </div>
                      );
                    })}
                  </div>
                )}
              </div>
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
            <State value={runs} empty={<p className="text-sm text-muted">No recent runs available.</p>}>
              {runRows}
            </State>
          </div>
        </TabsContent>
      </Tabs>
      {dialog}
      {describeDialog}
      {templateDialog}
    </Page>
  );
}

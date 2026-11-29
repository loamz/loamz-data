import { Waypoints, Plus } from "lucide-react";
import { useState } from "react";
import { Badge, Button, Dialog, DialogContent, DialogFooter, Input, Page, PageEmpty, Select, Tabs, TabsList, TabsTrigger, toast } from "@/design";
import { agentsUrl, listAgents } from "@/agents";
import { when } from "@/format";
import { go, type WorkflowTab } from "@/route";
import { approvals, createWorkflow, decide, listWorkflows, type Approval, type Workflow } from "@/workflows";
import { WorkflowDetail } from "./WorkflowDetail";
import { statusText } from "./model";
import { messageOf, ms, useData } from "./use";

const statusTone = { draft: "neutral", published: "success", paused: "warning", retired: "neutral" } as const;

export function Workflows({ ws, id, tab, run }: { ws: string; id: string | null; tab: WorkflowTab; run: string | null }) {
  if (!agentsUrl) {
    return (
      <Page title="Workflows">
        <PageEmpty icon={Waypoints} title="Loamz Agents is not available yet">Workflows run on Loamz Agents. Ask your administrator to connect it.</PageEmpty>
      </Page>
    );
  }
  return id ? <WorkflowDetail key={id} base={agentsUrl} ws={ws} id={id} tab={tab} run={run} /> : <WorkflowList base={agentsUrl} ws={ws} tab={tab} />;
}

function WorkflowList({ base, ws, tab }: { base: string; ws: string; tab: WorkflowTab }) {
  const flows = useData(() => listWorkflows(base, ws), `${base}-${ws}`);
  const waiting = useData(() => approvals(base), `${base}-approvals`, 15000);
  const [creating, setCreating] = useState(false);
  const count = waiting.data?.length ?? 0;
  const show = tab === "approvals" ? "approvals" : "workflows";

  return (
    <Page title="Workflows" subtitle="Steps that run in order: an agent does something, a person approves, a condition chooses the way." actions={<Button variant="primary" onClick={() => setCreating(true)}><Plus /> New workflow</Button>}>
      <Tabs value={show} onValueChange={(v) => go({ screen: "workflows", ws, id: null, tab: v === "approvals" ? "approvals" : "steps", run: null })}>
        <TabsList variant="line">
          <TabsTrigger value="workflows">Workflows</TabsTrigger>
          <TabsTrigger value="approvals">Approvals{count ? <Badge tone="accent" className="ml-1.5">{count}</Badge> : null}</TabsTrigger>
        </TabsList>
      </Tabs>
      {show === "workflows" ? <Table ws={ws} loading={flows.loading && !flows.data} error={flows.error} items={flows.data ?? []} onNew={() => setCreating(true)} /> : <Approvals ws={ws} items={waiting.data ?? []} loading={waiting.loading && !waiting.data} error={waiting.error} reload={waiting.reload} />}
      <CreateWorkflow base={base} ws={ws} open={creating} onClose={() => setCreating(false)} />
    </Page>
  );
}

function Table({ ws, items, loading, error, onNew }: { ws: string; items: Workflow[]; loading: boolean; error: unknown; onNew: () => void }) {
  if (loading) return <p className="text-sm text-muted">Loading…</p>;
  if (error) return <p className="text-sm text-danger" role="alert">{messageOf(error)}</p>;
  if (!items.length) return <PageEmpty icon={Waypoints} title="No workflows yet">Make one: pick an agent, then add an approval or a condition after it.</PageEmpty>;
  return (
    <div className="overflow-x-auto">
      <table className="w-full text-left text-sm">
        <thead className="text-muted"><tr><th className="p-2 font-medium">Name</th><th className="p-2 font-medium">State</th><th className="p-2 font-medium">Version</th><th className="p-2 font-medium">Steps</th><th className="p-2 font-medium">Changed</th></tr></thead>
        <tbody>
          {items.map((w) => (
            <tr key={w.id} className="h-10 cursor-pointer border-t border-border hover:bg-card-hover" onClick={() => go({ screen: "workflows", ws, id: w.id, tab: "steps", run: null })}>
              <td className="p-2"><a href={`/workflows/${w.id}`} className="font-medium text-foreground hover:underline" onClick={(e) => e.preventDefault()}>{w.name}</a></td>
              <td className="p-2"><Badge tone={statusTone[w.status]}>{statusText[w.status]}</Badge></td>
              <td className="p-2 tabular-nums text-muted">{w.published_version ? `v${w.published_version}` : "—"}</td>
              <td className="p-2 tabular-nums text-muted">{w.draft.steps.length}</td>
              <td className="p-2 text-muted" title={new Date(ms(w.updated_at)).toLocaleString()}>{when(ms(w.updated_at))}</td>
            </tr>
          ))}
        </tbody>
      </table>
    </div>
  );
}

function Approvals({ ws, items, loading, error, reload }: { ws: string; items: Approval[]; loading: boolean; error: unknown; reload: () => void }) {
  const [asking, setAsking] = useState<{ a: Approval; approved: boolean } | null>(null);
  const [comment, setComment] = useState("");
  const [busy, setBusy] = useState(false);
  if (loading) return <p className="text-sm text-muted">Loading…</p>;
  if (error) return <p className="text-sm text-danger" role="alert">{messageOf(error)}</p>;
  if (!items.length) return <PageEmpty icon={Waypoints} title="Nothing waits for you">When a workflow asks you to approve a step, it shows here.</PageEmpty>;
  const send = async () => {
    if (!asking || !agentsUrl) return;
    setBusy(true);
    try {
      await decide(agentsUrl, asking.a.run_id, asking.a.step, asking.approved, comment);
      toast.success(asking.approved ? "Approved." : "Rejected.");
      setAsking(null);
      setComment("");
      reload();
    } catch (e) {
      toast.error(messageOf(e));
    } finally {
      setBusy(false);
    }
  };
  return (
    <>
      <ul className="divide-y divide-border rounded-lg border border-border">
        {items.map((a) => (
          <li key={`${a.run_id}-${a.step}`} className="flex flex-wrap items-center gap-3 px-4 py-3">
            <div className="min-w-0 basis-full sm:flex-1 sm:basis-0">
              <p className="truncate text-sm font-medium">{a.workflow_name} <span className="font-normal text-muted">· step “{a.step}”</span></p>
              <p className="text-xs text-muted" title={new Date(ms(a.requested_at)).toLocaleString()}>Asked {when(ms(a.requested_at))}</p>
            </div>
            <Button variant="ghost" onClick={() => go({ screen: "workflows", ws, id: a.workflow_id, tab: "runs", run: a.run_id })}>See the run</Button>
            <Button variant="secondary" onClick={() => { setAsking({ a, approved: false }); setComment(""); }}>Reject</Button>
            <Button variant="primary" onClick={() => { setAsking({ a, approved: true }); setComment(""); }}>Approve</Button>
          </li>
        ))}
      </ul>
      <Dialog open={!!asking} onOpenChange={(o) => !o && setAsking(null)}>
        <DialogContent title={asking?.approved ? "Approve this step?" : "Reject this step?"} description={asking ? `${asking.a.workflow_name}, step ${asking.a.step}` : undefined}>
          <Input placeholder="A note for the record (optional)" value={comment} maxLength={500} onChange={(e) => setComment(e.target.value)} />
          <DialogFooter>
            <Button variant="ghost" onClick={() => setAsking(null)}>Cancel</Button>
            <Button variant="primary" disabled={busy} onClick={() => void send()}>{asking?.approved ? "Approve" : "Reject"}</Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>
    </>
  );
}

function CreateWorkflow({ base, ws, open, onClose }: { base: string; ws: string; open: boolean; onClose: () => void }) {
  const agents = useData(() => (open ? listAgents(base, ws) : Promise.resolve([])), `${base}-${ws}-${open}`);
  const [name, setName] = useState("");
  const [agent, setAgent] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const list = agents.data ?? [];
  const create = async () => {
    setBusy(true);
    setError("");
    try {
      const made = await createWorkflow(base, { name: name.trim(), data_workspace: ws, definition: { name: name.trim(), params: {}, steps: [{ id: "agent", kind: "agent", needs: [], agent: agent || list[0]?.id || "", prompt: "" }] } });
      onClose();
      setName("");
      go({ screen: "workflows", ws, id: made.id, tab: "steps", run: null });
    } catch (e) {
      setError(messageOf(e));
    } finally {
      setBusy(false);
    }
  };
  return (
    <Dialog open={open} onOpenChange={(o) => !o && onClose()}>
      <DialogContent title="New workflow" description="It starts with one agent step. Add the rest on the next screen.">
        <div className="space-y-3">
          <label className="block space-y-1"><span className="text-xs font-medium">Name</span><Input value={name} maxLength={80} autoFocus onChange={(e) => setName(e.target.value)} /></label>
          <label className="block space-y-1">
            <span className="text-xs font-medium">First agent</span>
            <Select value={agent || list[0]?.id || ""} onValueChange={setAgent} options={list.map((a) => ({ value: a.id, label: a.name }))} placeholder={agents.loading ? "Loading…" : "No agents yet"} />
            {!agents.loading && !list.length && <span className="block text-2xs text-muted">Make an agent under Agents first: a step needs one.</span>}
          </label>
          {error && <p className="text-xs text-danger" role="alert">{error}</p>}
        </div>
        <DialogFooter>
          <Button variant="ghost" onClick={onClose}>Cancel</Button>
          <Button variant="primary" disabled={busy || !name.trim() || !list.length} onClick={() => void create()}>Create</Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}

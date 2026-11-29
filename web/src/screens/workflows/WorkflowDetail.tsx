import { MoreHorizontal, Pause, Play, Plus, Rocket, Trash2 } from "lucide-react";
import { useMemo, useState } from "react";
import { Badge, Button, Dialog, DialogContent, DialogFooter, Input, Menu, MenuContent, MenuItem, Page, Tabs, TabsList, TabsTrigger, MenuTrigger, confirmAction, toast } from "@/design";
import { listAgents } from "@/agents";
import * as api from "@/api";
import { go, type WorkflowTab } from "@/route";
import { deleteWorkflow, getWorkflow, publish, renameWorkflow, saveDraft, setStatus, startRun, validateDraft, versions, type Definition, type Workflow } from "@/workflows";
import { Editor } from "./Editor";
import { RunsTab } from "./RunsTab";
import { TriggersTab } from "./TriggersTab";
import { VersionsTab } from "./VersionsTab";
import { problems, statusText } from "./model";
import { messageOf, useData } from "./use";

const tone = { draft: "neutral", published: "success", paused: "warning", retired: "neutral" } as const;

export function WorkflowDetail({ base, ws, id, tab, run }: { base: string; ws: string; id: string; tab: WorkflowTab; run: string | null }) {
  const flow = useData(() => getWorkflow(base, id), `${base}-${id}`);
  const agents = useData(() => listAgents(base, ws), `${base}-${ws}-agents`);
  const history = useData(() => versions(base, id), `${base}-${id}-versions-${flow.data?.published_version ?? 0}`);
  const [running, setRunning] = useState(false);
  const [renaming, setRenaming] = useState(false);
  const w = flow.data;
  const pipelines = useData(() => api.listPipelines(ws), `${ws}-pipelines`);
  // What the step cards call things: agents and pipelines by their names, not their ids.
  const names = useMemo(() => Object.fromEntries([...(agents.data ?? []).map((a) => [a.id, a.name]), ...(pipelines.data ?? []).map((p) => [p.id, p.name])]), [agents.data, pipelines.data]);
  const back = () => go({ screen: "workflows", ws, id: null, tab: "steps", run: null });
  const to = (t: WorkflowTab) => go({ screen: "workflows", ws, id, tab: t, run: null });

  if (!w) {
    return (
      <Page title="Workflow" onBack={back}>
        {flow.loading ? <p className="text-sm text-muted">Loading…</p> : <p className="text-sm text-danger" role="alert">{messageOf(flow.error)}</p>}
      </Page>
    );
  }

  const act = async (what: () => Promise<unknown>, done: string) => {
    try {
      await what();
      toast.success(done);
      flow.reload();
    } catch (e) {
      toast.error(messageOf(e));
    }
  };
  const live = w.status === "published" || w.status === "paused";

  return (
    <Page
      title={w.name}
      subtitle={`${statusText[w.status]}${w.published_version ? ` · version ${w.published_version}` : " · not published yet"}`}
      onBack={back}
      actions={
        <>
          <Badge tone={tone[w.status]}>{statusText[w.status]}</Badge>
          {live && (
            <Button variant="secondary" onClick={() => void act(() => setStatus(base, w.id, w.status === "paused" ? "published" : "paused"), w.status === "paused" ? "Resumed." : "Paused: new runs are refused.")}>
              {w.status === "paused" ? <><Play /> Resume</> : <><Pause /> Pause</>}
            </Button>
          )}
          <Button variant="primary" onClick={() => setRunning(true)}><Rocket /> Run</Button>
          <Menu>
            <MenuTrigger asChild><Button variant="ghost" size="icon" aria-label="More"><MoreHorizontal /></Button></MenuTrigger>
            <MenuContent align="end">
              <MenuItem onSelect={() => setRenaming(true)}>Rename</MenuItem>
              <MenuItem
                onSelect={() =>
                  void (async () => {
                    if (!(await confirmAction({ title: `Delete “${w.name}”?`, description: "Its runs and versions go too.", confirmLabel: "Delete", danger: true }))) return;
                    try {
                      await deleteWorkflow(base, w.id);
                      toast.success("Deleted.");
                      back();
                    } catch (e) {
                      toast.error(messageOf(e));
                    }
                  })()
                }
              >
                <Trash2 className="mr-2 size-4" /> Delete
              </MenuItem>
            </MenuContent>
          </Menu>
        </>
      }
    >
      <Tabs value={tab === "approvals" ? "steps" : tab} onValueChange={(v) => to(v as WorkflowTab)}>
        <TabsList variant="line">
          <TabsTrigger value="steps">Steps</TabsTrigger>
          <TabsTrigger value="runs">Runs</TabsTrigger>
          <TabsTrigger value="triggers">Triggers</TabsTrigger>
          <TabsTrigger value="versions">Versions{w.published_version ? <Badge className="ml-1.5">{w.published_version}</Badge> : null}</TabsTrigger>
        </TabsList>
      </Tabs>
      {tab === "runs" ? (
        <RunsTab base={base} ws={ws} w={w} run={run} definitions={history.data ?? []} names={names} />
      ) : tab === "triggers" ? (
        <TriggersTab base={base} w={w} />
      ) : tab === "versions" ? (
        <VersionsTab base={base} ws={ws} w={w} items={history.data ?? []} names={names} />
      ) : (
        <Editor
          key={w.updated_at}
          ws={ws}
          workflow={w}
          agents={agents.data ?? []}
          names={names}
          onSave={async (d: Definition) => {
            const errors = problems(d);
            if (errors.length) throw new Error(errors[0]);
            const saved = await saveDraft(base, w.id, d);
            const check = await validateDraft(base, w.id);
            flow.reload();
            return { saved, errors: check.errors };
          }}
          onPublish={() => act(async () => { await publish(base, w.id); history.reload(); }, "Published.")}
        />
      )}
      <RunDialog base={base} ws={ws} w={w} open={running} onClose={() => setRunning(false)} />
      <RenameDialog open={renaming} name={w.name} onClose={() => setRenaming(false)} onSave={(n) => act(() => renameWorkflow(base, w.id, n), "Renamed.").then(() => setRenaming(false))} />
    </Page>
  );
}

function RenameDialog({ open, name, onClose, onSave }: { open: boolean; name: string; onClose: () => void; onSave: (n: string) => Promise<void> }) {
  const [value, setValue] = useState(name);
  return (
    <Dialog open={open} onOpenChange={(o) => !o && onClose()}>
      <DialogContent title="Rename workflow">
        <Input value={value} maxLength={80} autoFocus onChange={(e) => setValue(e.target.value)} />
        <DialogFooter>
          <Button variant="ghost" onClick={onClose}>Cancel</Button>
          <Button variant="primary" disabled={!value.trim() || value === name} onClick={() => void onSave(value.trim())}>Save</Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}

/** What a run text box holds, back as the type the parameter had (`30` for a number, `true` for a yes/no, text otherwise). */
const typed = (text: string, was: unknown): unknown => (typeof was === "number" ? (Number.isFinite(Number(text)) && text !== "" ? Number(text) : text) : typeof was === "boolean" ? text === "true" : text);

function RunDialog({ base, ws, w, open, onClose }: { base: string; ws: string; w: Workflow; open: boolean; onClose: () => void }) {
  const defaults = w.draft.params ?? {};
  const names = Object.keys(defaults);
  const [values, setValues] = useState<Record<string, string>>({});
  const [chosen, setSource] = useState<"published" | "draft" | null>(null);
  const source = chosen ?? (w.published_version ? "published" : "draft");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const go2 = async () => {
    setBusy(true);
    setError("");
    try {
      const params = Object.fromEntries(names.filter((n) => values[n] !== undefined).map((n) => [n, typed(values[n] ?? "", defaults[n])]));
      const made = await startRun(base, w.id, source === "draft" ? { params, draft: true } : { params });
      onClose();
      go({ screen: "workflows", ws, id: w.id, tab: "runs", run: made.run_id });
    } catch (e) {
      setError(messageOf(e));
    } finally {
      setBusy(false);
    }
  };
  return (
    <Dialog open={open} onOpenChange={(o) => { if (!o) { setSource(null); setValues({}); onClose(); } }}>
      <DialogContent title="Run workflow" description={w.name}>
        <div className="space-y-3">
          <div className="flex gap-2 text-sm">
            <Button variant={source === "published" ? "secondary" : "ghost"} disabled={!w.published_version} onClick={() => setSource("published")}>{w.published_version ? `Published v${w.published_version}` : "Nothing published"}</Button>
            <Button variant={source === "draft" ? "secondary" : "ghost"} onClick={() => setSource("draft")}>Try the draft</Button>
          </div>
          {names.length ? names.map((n) => (
            <label key={n} className="block space-y-1">
              <span className="text-xs font-medium">{n}</span>
              <Input value={values[n] ?? String(defaults[n] ?? "")} onChange={(e) => setValues((v) => ({ ...v, [n]: e.target.value }))} />
            </label>
          )) : <p className="text-sm text-muted">It takes no parameters.</p>}
          {source === "draft" && <p className="text-2xs text-muted">Runs the draft as it is saved now. Only you can start a draft run.</p>}
          {error && <p className="text-xs text-danger" role="alert">{error}</p>}
        </div>
        <DialogFooter>
          <Button variant="ghost" onClick={onClose}>Cancel</Button>
          <Button variant="primary" disabled={busy} onClick={() => void go2()}><Plus /> Run</Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}

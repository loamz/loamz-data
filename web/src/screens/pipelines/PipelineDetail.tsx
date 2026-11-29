import { useEffect, useState } from "react";
import {
  CalendarClock,
  LockKeyhole,
  MoreHorizontal,
  Pause,
  Play,
  RotateCw,
  Trash2,
  UserCog,
  Workflow,
} from "lucide-react";
import {
  Badge,
  Body,
  Button,
  DetailBlock,
  DetailRow,
  Dialog,
  DialogContent,
  DialogFooter,
  Input,
  Menu,
  MenuContent,
  MenuItem,
  MenuTrigger,
  ObjectHeader,
  Page,
  PageEmpty,
  Select,
  Tabs,
  TabsContent,
  TabsList,
  TabsTrigger,
  WithRail,
  confirmAction,
  toast,
} from "@/design";
import * as api from "@/api";
import { AccessList } from "@/components/AccessList";
import { Principal } from "@/components/Principal";
import { PrincipalField } from "@/components/PrincipalField";
import {
  PipelinePauseBadge,
  pipelineScheduleToEnglish,
} from "@/components/pipelines/PipelineBits";
import { PipelineRunsTab } from "@/components/pipelines/PipelineRunsTab";
import { PipelineTasksTab } from "@/components/pipelines/PipelineTasksTab";
import { PipelineAuditTab } from "@/components/pipelines/PipelineAuditTab";
import { useLoad } from "@/hooks";
import { go } from "@/route";

function defaultParamValues(params?: api.PipelineParam[]): Record<string, string> {
  const out: Record<string, string> = {};
  for (const p of params ?? []) {
    if (p.default !== undefined && p.default !== null) {
      out[p.name] = String(p.default);
    } else if (p.type === "boolean") {
      out[p.name] = "false";
    } else {
      out[p.name] = "";
    }
  }
  return out;
}

function parseParamValues(
  params: api.PipelineParam[],
  raw: Record<string, string>,
): { ok: true; values: Record<string, unknown> } | { ok: false; error: string } {
  const values: Record<string, unknown> = {};
  for (const p of params) {
    const s = (raw[p.name] ?? "").trim();
    if (!s) {
      if (p.default === undefined) {
        return { ok: false, error: `Parameter "${p.name}" is required.` };
      }
      continue;
    }
    if (p.type === "number") {
      const n = Number(s);
      if (!Number.isFinite(n)) return { ok: false, error: `"${p.name}" must be a number.` };
      values[p.name] = n;
    } else if (p.type === "boolean") {
      values[p.name] = s === "true";
    } else {
      values[p.name] = s;
    }
  }
  return { ok: true, values };
}

function formatNotify(notify: api.PipelineDefinition["notify"]): string {
  if (!notify) return "None";
  if (Array.isArray(notify)) return notify.length ? notify.join(", ") : "None";
  return notify;
}

/** A pipeline's labels, in the details panel: add by typing and Enter, remove with the x. */
function Tags({ tags, canEdit, onChange }: { tags: string[]; canEdit: boolean; onChange: (tags: string[]) => Promise<void> }) {
  const [text, setText] = useState("");
  const add = () => {
    const tag = text.trim().toLowerCase().replace(/\s+/g, "-");
    setText("");
    if (tag && !tags.includes(tag)) void onChange([...tags, tag]);
  };
  return (
    <span className="flex min-w-0 flex-wrap items-center gap-1">
      {tags.map((t) => (
        <Badge key={t} tone="neutral">
          {t}
          {canEdit && (
            <button type="button" aria-label={`Remove tag ${t}`} className="cursor-pointer text-muted hover:text-danger" onClick={() => void onChange(tags.filter((x) => x !== t))}>
              ×
            </button>
          )}
        </Badge>
      ))}
      {!tags.length && !canEdit && <span className="text-xs text-muted">None</span>}
      {canEdit && (
        <input
          aria-label="Add a tag"
          value={text}
          placeholder="Add…"
          maxLength={40}
          onChange={(e) => setText(e.target.value)}
          onKeyDown={(e) => e.key === "Enter" && add()}
          onBlur={add}
          className="w-16 min-w-0 flex-1 bg-transparent text-xs outline-none placeholder:text-muted"
        />
      )}
    </span>
  );
}

export function PipelineDetail({
  ws,
  id,
  me,
}: {
  ws: string;
  id: string;
  me?: api.Me | null;
}) {
  // Until the person picks one: a pipeline that never ran opens on its tasks (what there is to do with it), any other on its runs.
  const [chosenTab, setTab] = useState<string | null>(null);
  const [handing, setHanding] = useState(false);
  const [heir, setHeir] = useState("");
  const [running, setRunning] = useState(false);
  const [paramDialogOpen, setParamDialogOpen] = useState(false);
  const [paramInputs, setParamInputs] = useState<Record<string, string>>({});
  const [paramError, setParamError] = useState("");

  const [backfillOpen, setBackfillOpen] = useState(false);
  const [bfFrom, setBfFrom] = useState("");
  const [bfTo, setBfTo] = useState("");
  const [bfReprocess, setBfReprocess] = useState<"none" | "failed" | "completed">("none");
  const [bfBusy, setBfBusy] = useState(false);
  const [bfError, setBfError] = useState("");
  const [bfPreview, setBfPreview] = useState<{ runs?: number; problem?: string } | null>(null);

  // How many runs the chosen range would make, asked before anything starts.
  useEffect(() => {
    setBfPreview(null);
    if (!backfillOpen || !bfFrom || !bfTo) return;
    let live = true;
    const timer = setTimeout(() => {
      api.previewBackfill(ws, id, { from: new Date(bfFrom).toISOString(), to: new Date(bfTo).toISOString(), reprocess: bfReprocess }).then(
        (p) => live && setBfPreview({ runs: p.runs }),
        (e: unknown) => live && setBfPreview({ problem: (e as Error).message }),
      );
    }, 400);
    return () => {
      live = false;
      clearTimeout(timer);
    };
  }, [backfillOpen, bfFrom, bfTo, bfReprocess, ws, id]);

  /** The last `hours` up to now, in the form a date-and-time field takes (local time). */
  const lastHours = (hours: number) => {
    const local = (d: Date) => new Date(d.getTime() - d.getTimezoneOffset() * 60000).toISOString().slice(0, 16);
    const now = new Date();
    setBfFrom(local(new Date(now.getTime() - hours * 3600000)));
    setBfTo(local(now));
  };

  const pipelineLoad = useLoad(() => api.getPipelineDetail(ws, id), `${ws}:${id}`);
  const runsLoad = useLoad(() => api.listPipelineRuns(ws, id, { limit: 30 }), `${ws}:${id}:runs`);

  const pipeline = pipelineLoad.data;
  const runs = runsLoad.data ?? [];
  const tab = chosenTab ?? (runsLoad.data?.length === 0 ? "tasks" : "runs");
  const org = me?.workspaces.find((w) => w.id === ws)?.org_id ?? "";
  const isStarting = pipeline?.state === "starting";

  // Poll while the pipeline is still being picked up (`starting`) or while any run is active.
  useEffect(() => {
    if (!isStarting) return;
    const t = setInterval(() => pipelineLoad.reload(), 3000);
    return () => clearInterval(t);
  }, [isStarting, pipelineLoad]);

  const anyRunActive = runs.some((r) => r.state === "running" || r.state === "queued");
  useEffect(() => {
    if (!anyRunActive) return;
    const t = setInterval(() => runsLoad.reload(), 2500);
    return () => clearInterval(t);
  }, [anyRunActive, runsLoad]);

  const canEdit = Boolean(
    me?.platform_admin ||
    me?.workspaces.find((w) => w.id === ws)?.admin ||
    (pipeline && me?.subject && pipeline.owner === me.subject)
  );

  const triggerRun = async (params?: Record<string, unknown>) => {
    if (!pipeline) return;
    setRunning(true);
    try {
      await api.runPipeline(ws, id, params);
      toast.success("Pipeline run requested", `Started execution for ${pipeline.name}`);
      setParamDialogOpen(false);
      setTab("runs");
      runsLoad.reload();
    } catch (err: any) {
      if (err?.status === 409 || err?.message?.includes("paused") || err?.message?.includes("409")) {
        toast.error("Cannot run pipeline", (err as Error).message || "Resume the pipeline before triggering a run.");
      } else {
        toast.error("Could not run pipeline", (err as Error).message);
      }
    } finally {
      setRunning(false);
    }
  };

  const handleRunClick = () => {
    if (!pipeline) return;
    if (pipeline.paused) {
      toast.error("Pipeline is paused", "Resume the pipeline before triggering a run.");
      return;
    }
    const defs = pipeline.definition.params ?? [];
    if (defs.length > 0) {
      setParamInputs(defaultParamValues(defs));
      setParamError("");
      setParamDialogOpen(true);
      return;
    }
    void triggerRun();
  };

  const handleParamSubmit = (e: React.FormEvent) => {
    e.preventDefault();
    if (!pipeline) return;
    const defs = pipeline.definition.params ?? [];
    const parsed = parseParamValues(defs, paramInputs);
    if (!parsed.ok) {
      setParamError(parsed.error);
      return;
    }
    setParamError("");
    void triggerRun(parsed.values);
  };

  const handleBackfillSubmit = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!bfFrom || !bfTo) {
      setBfError("Choose both start and end times.");
      return;
    }
    setBfBusy(true);
    setBfError("");
    try {
      const fromIso = new Date(bfFrom).toISOString();
      const toIso = new Date(bfTo).toISOString();
      const res = await api.backfillPipeline(ws, id, {
        from: fromIso,
        to: toIso,
        reprocess: bfReprocess,
      });
      toast.success("Backfill started", `${res.runs} ${res.runs === 1 ? "run" : "runs"} queued`);
      setBackfillOpen(false);
      runsLoad.reload();
    } catch (err) {
      setBfError((err as Error).message);
    } finally {
      setBfBusy(false);
    }
  };

  const handleTogglePause = async () => {
    if (!pipeline) return;
    try {
      if (pipeline.paused) {
        await api.resumePipeline(ws, id);
        toast.success("Pipeline resumed", "Schedule is active.");
      } else {
        await api.pausePipeline(ws, id);
        toast.success("Pipeline paused", "Schedule is paused.");
      }
      pipelineLoad.reload();
    } catch (err) {
      toast.error("Could not update schedule", (err as Error).message);
    }
  };

  const handleDrop = async () => {
    if (!pipeline) return;
    const ok = await confirmAction({
      title: `Drop ${pipeline.name}?`,
      description: `${pipeline.name} and its configuration will be removed.`,
      confirmLabel: "Drop",
      danger: true,
    });
    if (!ok) return;

    try {
      await api.drop(ws, id);
      toast.success(`Dropped ${pipeline.name}`);
      go({ screen: "pipelines", ws });
    } catch (e) {
      toast.error("Could not drop pipeline", (e as Error).message);
    }
  };

  const handleTransfer = async () => {
    if (!pipeline || !heir) return;
    try {
      await api.transfer(ws, id, heir);
      setHanding(false);
      setHeir("");
      toast.success("The owner was changed");
      pipelineLoad.reload();
    } catch (e) {
      toast.error("Could not change owner", (e as Error).message);
    }
  };

  if (pipelineLoad.error) {
    const is404 =
      pipelineLoad.error.message.includes("404") ||
      (pipelineLoad.error as any).status === 404 ||
      pipelineLoad.error.message.includes("not found");

    if (is404) {
      return (
        <Page title="Pipeline not found">
          <PageEmpty
            icon={LockKeyhole}
            title="You can't see this pipeline"
            action={<Button onClick={() => go({ screen: "pipelines", ws })}>Back to pipelines</Button>}
          >
            It was removed, or you do not have permission to view it.
          </PageEmpty>
        </Page>
      );
    }

    return (
      <Page title="Pipeline error">
        <PageEmpty icon={Workflow} title="Could not load pipeline">
          <p className="mb-4">{pipelineLoad.error.message}</p>
          <Button variant="secondary" onClick={() => pipelineLoad.reload()}>
            <RotateCw className="size-4" /> Try again
          </Button>
        </PageEmpty>
      </Page>
    );
  }

  if (pipelineLoad.loading && !pipeline) {
    return (
      <Body>
        <div className="py-24 text-center text-sm text-muted">Loading pipeline…</div>
      </Body>
    );
  }

  if (!pipeline) return null;

  const rail = (
    <div className="space-y-6 rounded-xl border border-border bg-card p-4">
      <DetailBlock title="Pipeline details">
        <DetailRow label="Schedule">
          {pipelineScheduleToEnglish(pipeline.schedule, pipeline.paused)}
        </DetailRow>
        <DetailRow label="Owner">
          <Principal id={pipeline.owner} />
        </DetailRow>
        <DetailRow label="Max active">
          {pipeline.definition.max_active_runs ?? 1} concurrent
        </DetailRow>
        <DetailRow label="Tags">
          <Tags
            tags={pipeline.definition.tags ?? []}
            canEdit={canEdit}
            onChange={async (tags) => {
              try {
                await api.savePipeline(ws, id, { ...pipeline.definition, tags });
                pipelineLoad.reload();
              } catch (e) {
                toast.error("Could not save the tags", (e as Error).message);
              }
            }}
          />
        </DetailRow>
        <DetailRow label="Notify">
          <span className="text-xs text-muted">{formatNotify(pipeline.definition.notify)}</span>
        </DetailRow>
        {pipeline.path && (
          <DetailRow label="Path">
            <span className="font-mono text-xs text-muted">{pipeline.path}</span>
          </DetailRow>
        )}
      </DetailBlock>

      {pipeline.definition.description && (
        <DetailBlock title="Description">
          <p className="text-xs text-muted">{pipeline.definition.description}</p>
        </DetailBlock>
      )}
    </div>
  );

  return (
    <Body>
      <ObjectHeader
        crumbs={[{ label: "Pipelines", onClick: () => go({ screen: "pipelines", ws }) }]}
        icon={Workflow}
        title={pipeline.name}
        tools={
          <div className="flex items-center gap-1.5">
            {isStarting ? <Badge tone="neutral">Starting…</Badge> : <PipelinePauseBadge paused={pipeline.paused} />}
          </div>
        }
        actions={
          <div className="flex items-center gap-2">
            <Button
              variant="primary"
              disabled={running || isStarting}
              onClick={handleRunClick}
            >
              <Play className="size-4" /> {isStarting ? "Starting…" : "Run now"}
            </Button>

            {pipeline.schedule && (
              <Button
                variant="secondary"
                disabled={isStarting || pipeline.paused}
                onClick={() => {
                  setBfError("");
                  setBackfillOpen(true);
                }}
              >
                <CalendarClock className="size-4" /> Backfill
              </Button>
            )}

            <Button
              variant="secondary"
              onClick={() => void handleTogglePause()}
            >
              {pipeline.paused ? (
                <>
                  <Play className="size-4" /> Resume
                </>
              ) : (
                <>
                  <Pause className="size-4" /> Pause
                </>
              )}
            </Button>

            <Menu>
              <MenuTrigger asChild>
                <Button variant="ghost" size="icon" aria-label="More options">
                  <MoreHorizontal className="size-4" />
                </Button>
              </MenuTrigger>
              <MenuContent align="end">
                <MenuItem onSelect={() => setHanding(true)}>
                  <UserCog className="size-4" /> Change owner…
                </MenuItem>
                <MenuItem className="text-danger" onSelect={() => void handleDrop()}>
                  <Trash2 className="size-4" /> Drop…
                </MenuItem>
              </MenuContent>
            </Menu>
          </div>
        }
      />

      {/* The task editor needs the width: the details panel steps aside there. */}
      <WithRail rail={tab === "tasks" ? null : rail}>
        <Tabs value={tab} onValueChange={setTab} className="flex flex-col gap-4">
          <TabsList variant="line">
            <TabsTrigger value="runs">Runs</TabsTrigger>
            <TabsTrigger value="tasks">Tasks</TabsTrigger>
            <TabsTrigger value="access">Permissions</TabsTrigger>
            <TabsTrigger value="audit">Audit</TabsTrigger>
          </TabsList>

          <TabsContent value="runs">
            <PipelineRunsTab
              ws={ws}
              pipelineId={id}
              steps={pipeline.definition.steps}
              runs={runs}
              loading={runsLoad.loading}
              onReload={() => runsLoad.reload()}
            />
          </TabsContent>

          <TabsContent value="tasks">
            <PipelineTasksTab
              ws={ws}
              pipelineId={id}
              definition={pipeline.definition}
              latestRun={runs[0] ?? null}
              canEdit={canEdit}
              onSaved={() => pipelineLoad.reload()}
            />
          </TabsContent>

          <TabsContent value="access">
            <AccessList ws={ws} id={id} kind="pipeline" />
          </TabsContent>

          <TabsContent value="audit">
            <PipelineAuditTab
              org={org}
              id={id}
            />
          </TabsContent>
        </Tabs>
      </WithRail>

      <Dialog open={handing} onOpenChange={setHanding}>
        <DialogContent
          title={`Change the owner of ${pipeline.name}`}
          description="The owner manages the pipeline and execution credentials. You keep any access given separately."
        >
          <div className="mt-4 space-y-4">
            <PrincipalField onChange={setHeir} />
            <DialogFooter>
              <Button variant="secondary" onClick={() => setHanding(false)}>
                Cancel
              </Button>
              <Button
                variant="primary"
                disabled={!heir}
                onClick={() => void handleTransfer()}
              >
                Change owner
              </Button>
            </DialogFooter>
          </div>
        </DialogContent>
      </Dialog>

      <Dialog open={paramDialogOpen} onOpenChange={setParamDialogOpen}>
        <DialogContent
          title={`Run ${pipeline.name} with parameters`}
          description="Values are checked against their types before the run starts."
        >
          <form className="mt-4 space-y-3" onSubmit={handleParamSubmit}>
            {(pipeline.definition.params ?? []).map((p) => (
              <div key={p.name} className="space-y-1">
                <label className="flex items-center justify-between text-xs font-medium text-foreground">
                  <span className="font-mono">{p.name}</span>
                  <span className="text-2xs text-muted">
                    {p.type}{p.default === undefined ? " · required" : ""}
                  </span>
                </label>
                {p.type === "boolean" ? (
                  <Select
                    aria-label={p.name}
                    value={paramInputs[p.name] ?? "false"}
                    onValueChange={(v) => setParamInputs((prev) => ({ ...prev, [p.name]: v }))}
                    options={[
                      { value: "true", label: "true" },
                      { value: "false", label: "false" },
                    ]}
                  />
                ) : (
                  <Input
                    aria-label={p.name}
                    type={p.type === "date" ? "date" : p.type === "number" ? "number" : "text"}
                    value={paramInputs[p.name] ?? ""}
                    onChange={(e) => setParamInputs((prev) => ({ ...prev, [p.name]: e.target.value }))}
                    placeholder={p.default !== undefined ? String(p.default) : ""}
                  />
                )}
                {p.description && <p className="text-2xs text-muted">{p.description}</p>}
              </div>
            ))}
            {paramError && <p role="alert" className="text-xs text-danger">{paramError}</p>}
            <DialogFooter>
              <Button type="button" variant="secondary" onClick={() => setParamDialogOpen(false)}>
                Cancel
              </Button>
              <Button type="submit" variant="primary" disabled={running}>
                <Play className="size-4" /> Run
              </Button>
            </DialogFooter>
          </form>
        </DialogContent>
      </Dialog>

      <Dialog open={backfillOpen} onOpenChange={setBackfillOpen}>
        <DialogContent
          title={`Backfill ${pipeline.name}`}
          description="Queue runs for scheduled periods between the start and end dates (up to 100 runs)."
        >
          <form className="mt-4 space-y-3" onSubmit={(e) => void handleBackfillSubmit(e)}>
            <div className="flex flex-wrap gap-1.5">
              <Button type="button" variant="secondary" size="sm" onClick={() => lastHours(24)}>Last 24 hours</Button>
              <Button type="button" variant="secondary" size="sm" onClick={() => lastHours(24 * 7)}>Last 7 days</Button>
              <Button type="button" variant="secondary" size="sm" onClick={() => lastHours(24 * 30)}>Last 30 days</Button>
            </div>
            <div className="space-y-1">
              <label className="text-xs font-medium text-foreground">From</label>
              <Input
                type="datetime-local"
                aria-label="Backfill from"
                value={bfFrom}
                onChange={(e) => setBfFrom(e.target.value)}
                required
              />
            </div>
            <div className="space-y-1">
              <label className="text-xs font-medium text-foreground">To</label>
              <Input
                type="datetime-local"
                aria-label="Backfill to"
                value={bfTo}
                onChange={(e) => setBfTo(e.target.value)}
                required
              />
            </div>
            <div className="space-y-1">
              <label className="text-xs font-medium text-foreground">Reprocess existing periods</label>
              <Select
                aria-label="Reprocess"
                value={bfReprocess}
                onValueChange={(v) => setBfReprocess(v as "none" | "failed" | "completed")}
                options={[
                  { value: "none", label: "None (skip already run)" },
                  { value: "failed", label: "Failed periods only" },
                  { value: "completed", label: "All completed periods" },
                ]}
              />
            </div>
            {bfError && <p role="alert" className="text-xs text-danger">{bfError}</p>}
            {bfPreview && (
              <p className={`text-xs ${bfPreview.problem ? "text-danger" : "text-foreground"}`} role="status">
                {bfPreview.problem ?? `This makes ${bfPreview.runs} ${bfPreview.runs === 1 ? "run" : "runs"}.`}
              </p>
            )}
            <DialogFooter>
              <Button type="button" variant="secondary" onClick={() => setBackfillOpen(false)}>
                Cancel
              </Button>
              <Button type="submit" variant="primary" disabled={bfBusy}>
                <CalendarClock className="size-4" /> {bfBusy ? "Starting…" : bfPreview?.runs ? `Start ${bfPreview.runs} ${bfPreview.runs === 1 ? "run" : "runs"}` : "Start backfill"}
              </Button>
            </DialogFooter>
          </form>
        </DialogContent>
      </Dialog>
    </Body>
  );
}

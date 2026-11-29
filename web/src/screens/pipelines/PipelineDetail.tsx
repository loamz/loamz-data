import { useEffect, useState } from "react";
import {
  ArrowLeft,
  CalendarClock,
  Copy,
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
import { PipelineEditor } from "@/components/PipelineEditor";
import { Principal } from "@/components/Principal";
import { PrincipalField } from "@/components/PrincipalField";
import {
  PipelinePauseBadge,
  pipelineScheduleToEnglish,
} from "@/components/pipelines/PipelineBits";
import { PipelineGraph } from "@/components/pipelines/PipelineGraph";
import { PipelineRunsTab } from "@/components/pipelines/PipelineRunsTab";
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

export function PipelineDetail({
  ws,
  id,
  me,
}: {
  ws: string;
  id: string;
  me?: api.Me | null;
}) {
  const [tab, setTab] = useState("runs");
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

  const pipelineLoad = useLoad(() => api.getPipelineDetail(ws, id), `${ws}:${id}`);
  const runsLoad = useLoad(() => api.listPipelineRuns(ws, id, { limit: 30 }), `${ws}:${id}:runs`);

  const pipeline = pipelineLoad.data;
  const runs = runsLoad.data ?? [];
  const org = me?.workspaces.find((w) => w.id === ws)?.org_id ?? "";
  const isStarting = pipeline?.state === "starting";

  // Poll while the pipeline is still being picked up (`starting`).
  useEffect(() => {
    if (!isStarting) return;
    const t = setInterval(() => pipelineLoad.reload(), 3000);
    return () => clearInterval(t);
  }, [isStarting, pipelineLoad]);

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
    <div className="space-y-4">
      <div className="rounded-xl border border-border bg-card p-4">
        <DetailBlock title="Pipeline details">
          <DetailRow label="ID">
            <span className="inline-flex items-center gap-1.5 font-mono text-xs text-muted">
              <span className="truncate">{pipeline.id.slice(0, 12)}…</span>
              <button
                type="button"
                aria-label="Copy pipeline ID"
                onClick={() => {
                  void navigator.clipboard.writeText(pipeline.id);
                  toast.success("Copied pipeline ID");
                }}
                className="cursor-pointer rounded p-0.5 text-muted hover:text-foreground"
              >
                <Copy className="size-3.5" />
              </button>
            </span>
          </DetailRow>
          <DetailRow label="Owner">
            <Principal id={pipeline.owner} />
          </DetailRow>
          <DetailRow label="Max active">
            {pipeline.definition.max_active_runs ?? 1} concurrent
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
          <div className="mt-4 border-t border-border pt-3">
            <p className="text-xs font-semibold text-foreground">Description</p>
            <p className="mt-1 text-xs text-muted">{pipeline.definition.description}</p>
          </div>
        )}
      </div>

      <div className="rounded-xl border border-border bg-card p-4">
        <DetailBlock title="Schedules & Triggers">
          <DetailRow label="Trigger">
            {pipelineScheduleToEnglish(pipeline.schedule, pipeline.paused)}
          </DetailRow>
          <div className="mt-2 flex flex-wrap items-center gap-2">
            <Button variant="secondary" size="sm" onClick={() => void handleTogglePause()}>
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
            {pipeline.schedule && (
              <Button
                variant="secondary"
                size="sm"
                disabled={isStarting || pipeline.paused}
                onClick={() => {
                  setBfError("");
                  setBackfillOpen(true);
                }}
              >
                <CalendarClock className="size-4" /> Backfill
              </Button>
            )}
          </div>
        </DetailBlock>
      </div>

      {(pipeline.definition.params?.length ?? 0) > 0 && (
        <div className="rounded-xl border border-border bg-card p-4">
          <DetailBlock title="Parameters">
            {(pipeline.definition.params ?? []).map((p) => (
              <DetailRow key={p.name} label={p.name}>
                <span className="font-mono text-xs text-muted">
                  {p.type}
                  {p.default !== undefined ? ` = ${String(p.default)}` : " (required)"}
                </span>
              </DetailRow>
            ))}
          </DetailBlock>
        </div>
      )}
    </div>
  );

  return (
    <Body>
      <div className="flex items-center gap-2">
        <Button
          variant="ghost"
          size="icon-sm"
          aria-label="Back to pipelines"
          onClick={() => go({ screen: "pipelines", ws })}
        >
          <ArrowLeft className="size-4" />
        </Button>
        <div className="min-w-0 flex-1">
          <ObjectHeader
            crumbs={[{ label: "Pipelines", onClick: () => go({ screen: "pipelines", ws }) }]}
            icon={Workflow}
            title={pipeline.name}
            tools={
              <div className="flex items-center gap-1.5">
                {isStarting && <Badge tone="neutral">Starting…</Badge>}
                <PipelinePauseBadge paused={pipeline.paused} />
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
        </div>
      </div>

      <WithRail rail={rail}>
        <Tabs value={tab} onValueChange={setTab} className="flex flex-col gap-4">
          <TabsList variant="line">
            <TabsTrigger value="runs">Runs</TabsTrigger>
            <TabsTrigger value="graph">Graph</TabsTrigger>
            <TabsTrigger value="definition">Definition</TabsTrigger>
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

          <TabsContent value="graph">
            <PipelineGraph
              ws={ws}
              definition={pipeline.definition}
              latestRun={runs[0] ?? null}
              onRetryStep={(stepId) => {
                if (runs[0]) {
                  api
                    .retryPipelineStep(ws, id, runs[0].id, stepId)
                    .then(() => {
                      toast.success("Step retry requested");
                      runsLoad.reload();
                    })
                    .catch((e) => toast.error("Could not retry step", (e as Error).message));
                }
              }}
            />
          </TabsContent>

          <TabsContent value="definition">
            <PipelineEditor ws={ws} id={id} canEdit={canEdit} />
          </TabsContent>

          <TabsContent value="access">
            <AccessList ws={ws} id={id} kind="pipeline" />
          </TabsContent>

          <TabsContent value="audit">
            <PipelineAuditTab
              org={org}
              ws={ws}
              id={id}
              name={pipeline.name}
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
            <DialogFooter>
              <Button type="button" variant="secondary" onClick={() => setBackfillOpen(false)}>
                Cancel
              </Button>
              <Button type="submit" variant="primary" disabled={bfBusy}>
                <CalendarClock className="size-4" /> {bfBusy ? "Starting…" : "Start backfill"}
              </Button>
            </DialogFooter>
          </form>
        </DialogContent>
      </Dialog>
    </Body>
  );
}

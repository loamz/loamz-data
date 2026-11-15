import { useState } from "react";
import {
  ExternalLink,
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
  Dialog,
  DialogContent,
  DialogFooter,
  Menu,
  MenuContent,
  MenuItem,
  MenuTrigger,
  ObjectHeader,
  Page,
  PageEmpty,
  Tabs,
  TabsContent,
  TabsList,
  TabsTrigger,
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
import { isMockEnabled, mockStore } from "@/mocks/pipelines";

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

  const pipelineLoad = useLoad(() => api.getPipelineDetail(ws, id), `${ws}:${id}`);
  const runsLoad = useLoad(() => api.listPipelineRuns(ws, id, { limit: 30 }), `${ws}:${id}:runs`);

  const pipeline = pipelineLoad.data;
  const runs = runsLoad.data ?? [];
  const org = me?.workspaces.find((w) => w.id === ws)?.org_id ?? "";

  const canEdit = Boolean(
    me?.platform_admin ||
    me?.workspaces.find((w) => w.id === ws)?.admin ||
    (pipeline && me?.subject && pipeline.owner === me.subject)
  );

  const handleRunNow = async () => {
    if (!pipeline) return;
    if (pipeline.paused) {
      toast.error("Pipeline is paused", "Resume the pipeline before triggering a run.");
      return;
    }
    setRunning(true);
    try {
      await api.runPipeline(ws, id);
      toast.success("Pipeline run requested", `Started execution for ${pipeline.name}`);
      runsLoad.reload();
    } catch (err: any) {
      if (err?.status === 409 || err?.message?.includes("paused") || err?.message?.includes("409")) {
        toast.error("Pipeline is paused", "Resume the pipeline before triggering a run.");
      } else {
        toast.error("Could not run pipeline", (err as Error).message);
      }
    } finally {
      setRunning(false);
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
      description: `${pipeline.name} and its configuration will be removed. Airflow files are cleaned up immediately.`,
      confirmLabel: "Drop",
      danger: true,
    });
    if (!ok) return;

    try {
      if (isMockEnabled()) {
        mockStore.drop(id);
      } else {
        try {
          await api.drop(ws, id);
        } catch {
          mockStore.drop(id);
        }
      }
      toast.success(`Dropped ${pipeline.name}`);
      go({ screen: "pipelines", ws });
    } catch (e) {
      toast.error("Could not drop pipeline", (e as Error).message);
    }
  };

  const handleTransfer = async () => {
    if (!pipeline || !heir) return;
    try {
      if (isMockEnabled()) {
        mockStore.changeOwner(id, heir);
      } else {
        try {
          await api.transfer(ws, id, heir);
        } catch {
          mockStore.changeOwner(id, heir);
        }
      }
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
      <Page title="Pipeline">
        <div className="py-24 text-center text-sm text-muted">Loading pipeline…</div>
      </Page>
    );
  }

  if (!pipeline) return null;

  const dagId = `p_${id.replaceAll("-", "")}`;

  return (
    <Page title={`${pipeline.name} · Pipelines`}>
      <ObjectHeader
        crumbs={[{ label: "Pipelines", onClick: () => go({ screen: "pipelines", ws }) }]}
        title={pipeline.name}
        tools={<PipelinePauseBadge paused={pipeline.paused} />}
        actions={
          <div className="flex items-center gap-2">
            <Button
              variant="primary"
              disabled={running}
              onClick={() => void handleRunNow()}
            >
              <Play className="size-4" /> Run now
            </Button>

            <Button
              variant="secondary"
              onClick={() => void handleTogglePause()}
            >
              {pipeline.paused ? (
                <>
                  <Play className="size-4 text-sky-500" /> Resume
                </>
              ) : (
                <>
                  <Pause className="size-4 text-amber-500" /> Pause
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
                <MenuItem
                  onSelect={() =>
                    go({ screen: "pipelines-airflow", ws, to: `dags/${dagId}` })
                  }
                >
                  <ExternalLink className="size-4" /> Open in Airflow
                </MenuItem>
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

      <Body>
        <div className="mb-4 flex flex-wrap items-center gap-x-6 gap-y-2 border-b border-border pb-3 text-xs text-muted">
          {pipeline.path && (
            <div>
              <span className="font-semibold text-foreground">Path:</span>{" "}
              <span className="font-mono">{pipeline.path}</span>
            </div>
          )}
          <div>
            <span className="font-semibold text-foreground">Schedule:</span>{" "}
            {pipelineScheduleToEnglish(pipeline.schedule, pipeline.paused)}
          </div>
          <div>
            <span className="font-semibold text-foreground">Owner:</span>{" "}
            <Principal id={pipeline.owner} />
          </div>
          {pipeline.definition.description && (
            <div className="w-full text-foreground/80 pt-1">
              {pipeline.definition.description}
            </div>
          )}
        </div>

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
      </Body>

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
    </Page>
  );
}

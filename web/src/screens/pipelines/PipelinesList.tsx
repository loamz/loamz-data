import { useState, useMemo } from "react";
import {
  MoreHorizontal,
  Pause,
  Play,
  Plus,
  RotateCw,
  Search,
  Workflow,
} from "lucide-react";
import {
  Badge,
  Body,
  Button,
  DataTable,
  Input,
  Menu,
  MenuContent,
  MenuItem,
  MenuTrigger,
  ObjectHeader,
  Page,
  PageEmpty,
  Segmented,
  toast,
  type Column,
} from "@/design";
import * as api from "@/api";
import type { PipelineSummary, PipelineLastRun } from "@/api";
import { Principal } from "@/components/Principal";
import {
  PipelinePauseBadge,
  PipelineStatusDots,
  nextRunToEnglish,
  pipelineScheduleToEnglish,
} from "@/components/pipelines/PipelineBits";
import { PipelineNewDialog } from "@/components/pipelines/PipelineNewDialog";
import { useLoad } from "@/hooks";
import { go } from "@/route";

export function PipelinesList({
  ws,
  me,
}: {
  ws: string;
  me?: api.Me | null;
}) {
  const [filterText, setFilterText] = useState("");
  const [stateFilter, setStateFilter] = useState<"all" | "active" | "paused">("all");
  const [creating, setCreating] = useState(false);
  const [actionBusyId, setActionBusyId] = useState<string | null>(null);

  const pipelinesLoad = useLoad(() => api.listPipelines(ws), ws);
  const { data: pipelines, loading, error, reload } = pipelinesLoad;

  const filtered = useMemo(() => {
    if (!pipelines) return [];
    const q = filterText.trim().toLowerCase();
    return pipelines.filter((p) => {
      if (stateFilter === "active" && p.paused) return false;
      if (stateFilter === "paused" && !p.paused) return false;
      if (!q) return true;
      return (
        p.name.toLowerCase().includes(q) ||
        p.path.toLowerCase().includes(q) ||
        (p.description ?? "").toLowerCase().includes(q)
      );
    });
  }, [pipelines, filterText, stateFilter]);

  const handleRunNow = async (p: PipelineSummary) => {
    setActionBusyId(`run-${p.id}`);
    try {
      await api.runPipeline(ws, p.id);
      toast.success("Pipeline run requested", `Started execution for ${p.name}`);
      reload();
    } catch (err: any) {
      if (err?.status === 409 || err?.message?.includes("paused") || err?.message?.includes("409")) {
        toast.error("Cannot run paused pipeline", "Resume the pipeline before triggering a run.");
      } else {
        toast.error("Could not run pipeline", (err as Error).message);
      }
    } finally {
      setActionBusyId(null);
    }
  };

  const handleTogglePause = async (p: PipelineSummary) => {
    setActionBusyId(`pause-${p.id}`);
    try {
      if (p.paused) {
        await api.resumePipeline(ws, p.id);
        toast.success("Pipeline resumed", `${p.name} schedule is now active.`);
      } else {
        await api.pausePipeline(ws, p.id);
        toast.success("Pipeline paused", `${p.name} schedule is paused.`);
      }
      reload();
    } catch (err) {
      toast.error("Could not update pipeline", (err as Error).message);
    } finally {
      setActionBusyId(null);
    }
  };

  const columns: Column<PipelineSummary>[] = [
    {
      key: "name",
      header: "Pipeline",
      cell: (p) => (
        <div className="flex flex-col min-w-[160px] py-1">
          <button
            type="button"
            onClick={() => go({ screen: "pipeline", ws, id: p.id })}
            className="text-left font-medium text-foreground hover:text-accent hover:underline text-sm truncate"
          >
            {p.name}
          </button>
          <span className="font-mono text-2xs text-muted truncate" title={p.path}>
            {p.path}
          </span>
        </div>
      ),
    },
    {
      key: "state",
      header: "State",
      width: "fit",
      cell: (p) => <PipelinePauseBadge paused={p.paused} />,
    },
    {
      key: "description",
      header: "Description",
      cell: (p) => (
        <span className="line-clamp-1 text-xs text-muted max-w-[240px]" title={p.description}>
          {p.description || "—"}
        </span>
      ),
    },
    {
      key: "last_runs",
      header: "Last 5 runs",
      cell: (p) => {
        const dots = p.last_run ? [p.last_run] : [];
        return <PipelineStatusDots pipelineId={p.id} ws={ws} lastRuns={dots} />;
      },
    },
    {
      key: "schedule",
      header: "Schedule",
      cell: (p) => (
        <span className="text-xs text-muted">
          {pipelineScheduleToEnglish(p.schedule, p.paused)}
        </span>
      ),
    },
    {
      key: "owner",
      header: "Owner",
      cell: (p) => <Principal id={p.owner} />,
    },
    {
      key: "next_run",
      header: "Next run",
      cell: (p) => (
        <span className="text-xs text-muted font-mono">
          {nextRunToEnglish(p.next_run_ms, p.paused)}
        </span>
      ),
    },
    {
      key: "menu",
      header: "",
      width: "fit",
      align: "right",
      cell: (p) => (
        <Menu>
          <MenuTrigger asChild>
            <Button
              variant="ghost"
              size="icon"
              aria-label="Actions"
              disabled={actionBusyId !== null}
            >
              <MoreHorizontal className="size-4" />
            </Button>
          </MenuTrigger>
          <MenuContent align="end">
            <MenuItem onSelect={() => void handleRunNow(p)}>
              <Play className="size-4 text-emerald-500" /> Run now
            </MenuItem>
            <MenuItem onSelect={() => void handleTogglePause(p)}>
              {p.paused ? (
                <>
                  <Play className="size-4 text-sky-500" /> Resume
                </>
              ) : (
                <>
                  <Pause className="size-4 text-amber-500" /> Pause
                </>
              )}
            </MenuItem>
          </MenuContent>
        </Menu>
      ),
    },
  ];

  return (
    <Page title="Pipelines">
      <ObjectHeader
        title="Pipelines"
        tools={pipelines ? <Badge tone="neutral">{pipelines.length}</Badge> : undefined}
        actions={
          <Button variant="primary" onClick={() => setCreating(true)}>
            <Plus className="size-4" /> New pipeline
          </Button>
        }
      />

      <Body>
        {error ? (
          <PageEmpty icon={Workflow} title="Pipelines could not be loaded">
            <p className="mb-4">{error.message}</p>
            <Button variant="secondary" onClick={() => reload()}>
              <RotateCw className="size-4" /> Try again
            </Button>
          </PageEmpty>
        ) : loading && !pipelines ? (
          <div className="py-16 text-center text-sm text-muted">Loading pipelines…</div>
        ) : pipelines && pipelines.length === 0 ? (
          <PageEmpty
            icon={Workflow}
            title="No pipelines yet"
            action={
              <Button variant="primary" onClick={() => setCreating(true)}>
                <Plus className="size-4" /> New pipeline
              </Button>
            }
          >
            A pipeline is several steps with dependencies, run by Apache Airflow as you.
            Where a job runs one file or one statement, a pipeline coordinates complex workflows with retries and schedules.
          </PageEmpty>
        ) : (
          <div className="space-y-4">
            <div className="flex flex-col gap-3 sm:flex-row sm:items-center sm:justify-between">
              <div className="relative flex-1 max-w-sm">
                <Search className="absolute left-2.5 top-2.5 size-4 text-muted pointer-events-none" />
                <Input
                  className="pl-8 text-xs"
                  placeholder="Filter by name or path…"
                  value={filterText}
                  onChange={(e) => setFilterText(e.target.value)}
                  aria-label="Filter pipelines"
                />
              </div>

              <Segmented
                label="Pipeline state filter"
                value={stateFilter}
                onChange={(v) => setStateFilter(v as any)}
                options={[
                  { value: "all", label: "All" },
                  { value: "active", label: "Active" },
                  { value: "paused", label: "Paused" },
                ]}
              />
            </div>

            {filtered.length === 0 ? (
              <div className="rounded-xl border border-border bg-card p-12 text-center text-xs text-muted">
                No pipelines match your filter.
                <div className="mt-3">
                  <Button
                    variant="secondary"
                    size="sm"
                    onClick={() => {
                      setFilterText("");
                      setStateFilter("all");
                    }}
                  >
                    Clear filters
                  </Button>
                </div>
              </div>
            ) : (
              <div className="overflow-hidden rounded-xl border border-border bg-card">
                <DataTable<PipelineSummary>
                  columns={columns}
                  rows={filtered}
                  rowKey={(p) => p.id}
                />
              </div>
            )}
          </div>
        )}
      </Body>

      {creating && (
        <PipelineNewDialog
          ws={ws}
          onClose={() => setCreating(false)}
          onCreated={(id) => {
            setCreating(false);
            go({ screen: "pipeline", ws, id });
          }}
        />
      )}
    </Page>
  );
}

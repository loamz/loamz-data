import { Briefcase, Calendar, MoreHorizontal, Play, Plus, Search, Upload } from "lucide-react";
import { useEffect, useState } from "react";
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
  Segmented,
  Tabs,
  TabsContent,
  TabsList,
  TabsTrigger,
  Tooltip,
  TooltipProvider,
  confirmAction,
  toast,
  type Column,
} from "@/design";
import * as api from "@/api";
import { IngestWizard } from "@/components/IngestWizard";
import { NewJob } from "@/components/NewJob";
import { StateBadge, span } from "@/components/RunBits";
import { Principal } from "@/components/Principal";
import { cadenceToEnglish, triggerDescription } from "@/cron";
import { shortId } from "@/kinds";
import { when } from "@/format";
import { useLoad } from "@/hooks";
import { go } from "@/route";

function statusDotColor(state: api.RunState): string {
  switch (state) {
    case "succeeded":
      return "bg-emerald-500";
    case "failed":
    case "timed_out":
      return "bg-rose-500";
    case "running":
    case "queued":
      return "bg-sky-500 animate-pulse";
    case "cancelled":
    default:
      return "bg-zinc-400";
  }
}

/** Renders the last 5 runs of a job definition as small colored status dots with tooltips. */
function StatusDots({ runs, ws }: { runs: api.Run[]; ws: string }) {
  if (runs.length === 0) {
    return <span className="text-xs text-muted">—</span>;
  }
  // Up to 5 most recent runs, displayed chronologically (oldest to newest)
  const recent = [...runs].slice(0, 5).reverse();

  return (
    <TooltipProvider>
      <div className="flex items-center gap-1.5 py-1">
        {recent.map((r) => {
          const tip = `${r.state.replace("_", " ")} · ${when(r.created_ms)}${r.run_ms >= 0 ? ` · ${span(r.run_ms)}` : ""}`;
          return (
            <Tooltip
              key={r.id}
              label={tip}
            >
              <button
                type="button"
                aria-label={`Run ${shortId(r.id)}: ${r.state}`}
                onClick={(e) => {
                  e.stopPropagation();
                  go({ screen: "run", ws, id: r.id });
                }}
                className={`h-2.5 w-2.5 rounded-full transition-transform hover:scale-125 focus:outline-none ${statusDotColor(
                  r.state
                )}`}
              />
            </Tooltip>
          );
        })}
      </div>
    </TooltipProvider>
  );
}

/**
 * Jobs & Pipelines Screen: Databricks-style job definitions list and flat runs history.
 */
export function Jobs({ ws, initialTab = "jobs" }: { ws: string; initialTab?: "jobs" | "runs" }) {
  const [topTab, setTopTab] = useState<string>(initialTab);
  useEffect(() => {
    setTopTab(initialTab);
  }, [initialTab]);
  const [creating, setCreating] = useState(false);
  const [ingesting, setIngesting] = useState(false);
  const [nameFilter, setNameFilter] = useState("");
  const [ownerFilter, setOwnerFilter] = useState<"all" | "mine">("all");
  const [runListFilter, setRunListFilter] = useState("");

  const whoAmI = useLoad(api.me, "me");
  const me = whoAmI.data;

  const schedulesLoad = useLoad(() => api.schedules(ws), ws);
  const runsLoad = useLoad(() => api.runs(ws, { kind: "job", limit: 200 }), ws);
  const computesLoad = useLoad(() => api.computeTargets(ws), ws);

  const schedules = schedulesLoad.data ?? [];
  const allRuns = runsLoad.data ?? [];
  const live = allRuns.some(api.isRunning);

  const { reload: reloadRuns } = runsLoad;
  const { reload: reloadSchedules } = schedulesLoad;

  useEffect(() => {
    if (!live) return;
    const t = setInterval(reloadRuns, 2500);
    return () => clearInterval(t);
  }, [live, reloadRuns]);

  // Group runs by schedule_id for the last-5 status dots
  const runsByScheduleId = new Map<string, api.Run[]>();
  for (const r of allRuns) {
    if (!r.schedule_id) continue;
    const list = runsByScheduleId.get(r.schedule_id);
    if (list) list.push(r);
    else runsByScheduleId.set(r.schedule_id, [r]);
  }

  // Filtered schedules for the Jobs tab
  const filteredSchedules = schedules.filter((s) => {
    if (nameFilter.trim() && !s.name.toLowerCase().includes(nameFilter.trim().toLowerCase())) {
      return false;
    }
    if (ownerFilter === "mine" && me) {
      const myUser = `user:${me.subject}`;
      if (s.owner && s.owner !== me.subject && s.owner !== myUser) {
        return false;
      }
    }
    return true;
  });

  const handleRunNow = async (s: api.Schedule, e: React.MouseEvent) => {
    e.stopPropagation();
    try {
      await api.runSchedule(ws, s.id);
      toast.success("Job run requested");
      reloadRuns();
    } catch (err) {
      if (err instanceof api.ApiError && err.status === 409) {
        toast.error("A run of this schedule is already waiting");
      } else {
        toast.error("Could not run job", (err as Error).message);
      }
    }
  };

  const handlePauseResume = async (s: api.Schedule) => {
    try {
      if (s.state === "active") {
        await api.pauseSchedule(ws, s.id);
        toast.success("Schedule paused");
      } else {
        await api.resumeSchedule(ws, s.id);
        toast.success("Schedule resumed");
      }
      reloadSchedules();
    } catch (err) {
      toast.error("Could not update schedule", (err as Error).message);
    }
  };

  const handleDelete = async (s: api.Schedule) => {
    const ok = await confirmAction({
      title: "Delete schedule?",
      description: `Delete "${s.name}"? It will no longer run automatically.`,
      confirmLabel: "Delete",
      danger: true,
    });
    if (!ok) return;
    try {
      await api.deleteSchedule(ws, s.id);
      toast.success("Schedule deleted");
      reloadSchedules();
    } catch (err) {
      toast.error("Could not delete schedule", (err as Error).message);
    }
  };

  // Columns for the Job Definitions table
  const jobColumns: Column<api.Schedule>[] = [
    {
      key: "name",
      header: "Name",
      width: "fill",
      cell: (s) => {
        const ingest = s.definition?.kind === "ingest" ? (s.definition.ingest ?? s.definition) : null;
        return (
          <div className="flex flex-col gap-0.5">
            <span className="font-medium text-accent hover:underline">
              {s.name}
            </span>
            {ingest && (
              <span className="text-2xs text-muted">
                Ingest: {ingest.folder || "/"} → {ingest.target}
              </span>
            )}
          </div>
        );
      },
    },
    {
      key: "trigger",
      header: "Trigger",
      cell: (s) => {
        const desc = triggerDescription(s);
        const isActive = s.state === "active";
        return (
          <div className="flex flex-col gap-0.5">
            <div className="flex items-center gap-1.5">
              <span className={`inline-block h-2 w-2 rounded-full ${isActive ? "bg-emerald-500" : "bg-amber-500"}`} />
              <span className="text-xs font-medium text-foreground">{desc.status}</span>
            </div>
            <span className="text-2xs text-muted">{desc.cadenceText}</span>
          </div>
        );
      },
    },
    {
      key: "owner",
      header: "Run as",
      cell: (s) => <Principal id={s.owner} />,
    },
    {
      key: "tags",
      header: "Tags",
      cell: (s) => (
        <span className="text-xs text-muted">
          {s.tags && s.tags.length > 0 ? s.tags.join(", ") : "—"}
        </span>
      ),
    },
    {
      key: "recent_runs",
      header: "Last 5 runs",
      cell: (s) => <StatusDots runs={runsByScheduleId.get(s.id) ?? []} ws={ws} />,
    },
    {
      key: "actions",
      header: "",
      align: "right",
      cell: (s) => (
        <div className="flex items-center justify-end gap-1" onClick={(e) => e.stopPropagation()}>
          <Button variant="ghost" size="sm" onClick={(e) => handleRunNow(s, e)}>
            <Play className="h-3.5 w-3.5" /> Run now
          </Button>
          <Menu>
            <MenuTrigger asChild>
              <Button variant="ghost" size="icon" className="h-8 w-8 text-muted hover:text-foreground">
                <MoreHorizontal className="h-4 w-4" />
              </Button>
            </MenuTrigger>
            <MenuContent align="end">
              <MenuItem onClick={() => handlePauseResume(s)}>
                {s.state === "active" ? "Pause schedule" : "Resume schedule"}
              </MenuItem>
              <MenuItem className="text-danger" onClick={() => handleDelete(s)}>
                Delete schedule
              </MenuItem>
            </MenuContent>
          </Menu>
        </div>
      ),
    },
  ];

  // Columns for the Runs history tab (from original Jobs screen)
  const flatRuns = allRuns.filter((r) =>
    r.title.toLowerCase().includes(runListFilter.trim().toLowerCase())
  );
  const runColumns: Column<api.Run>[] = [
    { key: "state", header: "Status", cell: (r) => <StateBadge state={r.state} /> },
    {
      key: "title",
      header: "What ran",
      width: "fill",
      cell: (r) => <span className="font-medium text-accent">{r.title}</span>,
    },
    {
      key: "by",
      header: "By",
      cell: (r) => (
        <Principal id={r.requested_by.includes(":") ? r.requested_by : `user:${r.requested_by}`} />
      ),
    },
    {
      key: "on",
      header: "Sandbox on",
      cell: (r) => computesLoad.data?.find((c) => c.id === r.target_id)?.name ?? "removed",
    },
    { key: "at", header: "Started", cell: (r) => when(r.created_ms) },
    {
      key: "took",
      header: "Duration",
      align: "right",
      cell: (r) => (r.run_ms >= 0 ? span(r.run_ms) : ""),
    },
  ];

  return (
    <Body>
      <ObjectHeader
        icon={Briefcase}
        title="Jobs"
        actions={
          <div className="flex items-center gap-2">
            <Button variant="secondary" onClick={() => setIngesting(true)}>
              <Upload /> Ingest data
            </Button>
            <Button variant="primary" onClick={() => setCreating(true)}>
              <Plus /> New job
            </Button>
          </div>
        }
      />

      <Tabs value={topTab} onValueChange={setTopTab}>
        <TabsList>
          <TabsTrigger value="jobs">Jobs</TabsTrigger>
          <TabsTrigger value="runs">Runs</TabsTrigger>
        </TabsList>

        <TabsContent value="jobs" className="mt-4 space-y-4">
          <div className="flex flex-wrap items-center justify-between gap-3">
            <div className="flex items-center gap-2">
              <div className="relative w-64">
                <Search className="absolute left-2.5 top-2.5 h-4 w-4 text-muted pointer-events-none" />
                <Input
                  value={nameFilter}
                  onChange={(e) => setNameFilter(e.target.value)}
                  placeholder="Filter by name…"
                  className="pl-8 text-xs"
                />
              </div>
              <Segmented
                value={ownerFilter}
                onChange={(v) => setOwnerFilter(v as "all" | "mine")}
                label="Filter by owner"
                options={[
                  { value: "all", label: "All" },
                  { value: "mine", label: "Owned by me" },
                ]}
              />
            </div>
            <span className="text-xs text-muted">
              {schedulesLoad.loading && !schedulesLoad.data
                ? "Loading…"
                : `${filteredSchedules.length} ${filteredSchedules.length === 1 ? "job" : "jobs"}`}
            </span>
          </div>

          <DataTable
            columns={jobColumns}
            rows={filteredSchedules}
            rowKey={(s) => s.id}
            onOpen={(s) => go({ screen: "job", ws, id: s.id })}
            empty={
              schedulesLoad.error?.message ??
              (nameFilter
                ? "No matching jobs found."
                : "No job definitions yet. Create a schedule to automate runs over your data.")
            }
          />
        </TabsContent>

        <TabsContent value="runs" className="mt-4">
          <DataTable
            columns={runColumns}
            rows={flatRuns}
            rowKey={(r) => r.id}
            onOpen={(r) => go({ screen: "run", ws, id: r.id })}
            filter={runListFilter}
            onFilter={setRunListFilter}
            count={
              runsLoad.loading && !runsLoad.data
                ? "Loading…"
                : `${flatRuns.length} ${flatRuns.length === 1 ? "run" : "runs"}`
            }
            empty={
              runsLoad.error?.message ??
              (runListFilter
                ? "No matching runs."
                : "No jobs yet. A job runs a Python script over tables and volumes you choose, and saves what it writes.")
            }
          />
        </TabsContent>
      </Tabs>

      <NewJob
        ws={ws}
        open={creating}
        onOpenChange={setCreating}
        onStarted={(r) => {
          toast.success("Job started");
          reloadRuns();
          go({ screen: "run", ws, id: r.id });
        }}
      />
      <IngestWizard
        ws={ws}
        open={ingesting}
        onOpenChange={setIngesting}
        onSuccess={() => {
          reloadSchedules();
          reloadRuns();
        }}
      />
    </Body>
  );
}

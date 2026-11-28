import { Briefcase, FileCode, MoreHorizontal, Play, Plus, Search, TerminalSquare, Upload } from "lucide-react";
import { useEffect, useMemo, useState } from "react";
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
  PageEmpty,
  Segmented,
  Select,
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
import { cadenceToEnglish } from "@/cron";
import { filterRuns, filterSchedules, summarizeLast24h, type JobsTabFilter, type RunsTimeFilter } from "@/jobRuns";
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

/** Renders the last run state dot (and up to 5 recent runs) with tooltips. */
function LastRunDots({ runs, ws }: { runs: api.Run[]; ws: string }) {
  if (runs.length === 0) {
    return <span className="text-xs text-muted">—</span>;
  }
  const recent = [...runs].slice(0, 5).reverse();

  return (
    <TooltipProvider>
      <div className="flex items-center gap-1.5 py-1">
        {recent.map((r) => {
          const tip = `${r.state.replace("_", " ")} · ${when(r.created_ms)}${r.run_ms >= 0 ? ` · ${span(r.run_ms)}` : ""}`;
          return (
            <Tooltip key={r.id} label={tip}>
              <button
                type="button"
                aria-label={`Run ${shortId(r.id)}: ${r.state}`}
                onClick={(e) => {
                  e.stopPropagation();
                  go({ screen: "run", ws, id: r.id });
                }}
                className={`h-2.5 w-2.5 rounded-full transition-transform hover:scale-125 focus:outline-none ${statusDotColor(
                  r.state,
                )}`}
              />
            </Tooltip>
          );
        })}
      </div>
    </TooltipProvider>
  );
}

/** A 24-hour status stripe (green, red, running) above the Runs table. */
function LastDayStripe({ runs }: { runs: api.Run[] }) {
  const summary = useMemo(() => summarizeLast24h(runs), [runs]);
  if (summary.total === 0) {
    return (
      <div className="rounded-md border border-border bg-card px-3 py-2 text-xs text-muted">
        Last 24 hours: no runs recorded.
      </div>
    );
  }
  const pct = (n: number) => `${Math.max(2, Math.round((n / summary.total) * 100))}%`;
  return (
    <div className="space-y-1.5 rounded-md border border-border bg-card px-3 py-2.5">
      <div className="flex flex-wrap items-center justify-between gap-2 text-xs">
        <span className="font-medium text-foreground">Last 24 hours</span>
        <div className="flex flex-wrap items-center gap-3 text-muted">
          <span className="inline-flex items-center gap-1.5">
            <span className="h-2 w-2 rounded-full bg-emerald-500" />
            {summary.succeeded} succeeded
          </span>
          <span className="inline-flex items-center gap-1.5">
            <span className="h-2 w-2 rounded-full bg-rose-500" />
            {summary.failed} failed
          </span>
          <span className="inline-flex items-center gap-1.5">
            <span className="h-2 w-2 rounded-full bg-sky-500" />
            {summary.running} running
          </span>
          {summary.cancelled > 0 && (
            <span className="inline-flex items-center gap-1.5">
              <span className="h-2 w-2 rounded-full bg-zinc-400" />
              {summary.cancelled} cancelled
            </span>
          )}
        </div>
      </div>
      <div className="flex h-2 w-full overflow-hidden rounded-full bg-background/60" role="img" aria-label={`Last 24 hours: ${summary.succeeded} succeeded, ${summary.failed} failed, ${summary.running} running`}>
        {summary.succeeded > 0 && (
          <div style={{ width: pct(summary.succeeded) }} className="h-full bg-emerald-500" title={`${summary.succeeded} succeeded`} />
        )}
        {summary.running > 0 && (
          <div style={{ width: pct(summary.running) }} className="h-full bg-sky-500" title={`${summary.running} running`} />
        )}
        {summary.failed > 0 && (
          <div style={{ width: pct(summary.failed) }} className="h-full bg-rose-500" title={`${summary.failed} failed`} />
        )}
        {summary.cancelled > 0 && (
          <div style={{ width: pct(summary.cancelled) }} className="h-full bg-zinc-400" title={`${summary.cancelled} cancelled`} />
        )}
      </div>
    </div>
  );
}

/**
 * Jobs Screen: job definitions list, flat runs history, and a placeholder for Pipelines (0009, hidden until offered).
 */
export function Jobs({ ws, initialTab = "jobs" }: { ws: string; initialTab?: "jobs" | "runs" }) {
  const [topTab, setTopTab] = useState<string>(initialTab);
  useEffect(() => {
    setTopTab(initialTab);
  }, [initialTab]);
  const [creating, setCreating] = useState(false);
  const [ingesting, setIngesting] = useState(false);
  const [nameFilter, setNameFilter] = useState("");
  const [jobsTab, setJobsTab] = useState<JobsTabFilter>("all");

  // Runs tab filters
  const [runListFilter, setRunListFilter] = useState("");
  const [runStateFilter, setRunStateFilter] = useState<api.RunState | "all">("all");
  const [runPersonFilter, setRunPersonFilter] = useState<string>("all");
  const [runJobFilter, setRunJobFilter] = useState<string>("all");
  const [runTimeFilter, setRunTimeFilter] = useState<RunsTimeFilter>("all");

  // Multi-step DAG pipelines (proposal 0009) are hidden until the server offers them.
  const pipelinesOffered = false;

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

  const runsByScheduleId = useMemo(() => {
    const map = new Map<string, api.Run[]>();
    for (const r of allRuns) {
      if (!r.schedule_id) continue;
      const list = map.get(r.schedule_id);
      if (list) list.push(r);
      else map.set(r.schedule_id, [r]);
    }
    return map;
  }, [allRuns]);

  const filteredSchedules = useMemo(
    () => filterSchedules(schedules, { tab: jobsTab, name: nameFilter, mySubject: me?.subject }),
    [schedules, jobsTab, nameFilter, me?.subject],
  );

  const peopleOptions = useMemo(() => {
    const set = new Set<string>();
    for (const r of allRuns) {
      if (r.requested_by) set.add(r.requested_by);
    }
    return [{ value: "all", label: "Anyone" }, ...[...set].sort().map((p) => ({ value: p, label: p }))];
  }, [allRuns]);

  const jobFilterOptions = useMemo(
    () => [
      { value: "all", label: "All jobs" },
      { value: "adhoc", label: "Ad-hoc runs" },
      ...schedules.map((s) => ({ value: s.id, label: s.name })),
    ],
    [schedules],
  );

  const flatRuns = useMemo(
    () =>
      filterRuns(allRuns, {
        text: runListFilter,
        state: runStateFilter,
        person: runPersonFilter,
        job: runJobFilter,
        time: runTimeFilter,
      }),
    [allRuns, runListFilter, runStateFilter, runPersonFilter, runJobFilter, runTimeFilter],
  );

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

  const jobColumns: Column<api.Schedule>[] = [
    {
      key: "name",
      header: "Name",
      width: "fill",
      cell: (s) => (
        <div className="flex flex-col gap-0.5">
          <span className="font-medium text-accent hover:underline">{s.name}</span>
          {s.last_error && (
            <span className="line-clamp-1 text-2xs text-danger">{s.last_error}</span>
          )}
        </div>
      ),
    },
    {
      key: "last_run",
      header: "Last run",
      cell: (s) => <LastRunDots runs={runsByScheduleId.get(s.id) ?? []} ws={ws} />,
    },
    {
      key: "schedule",
      header: "Schedule",
      cell: (s) => (
        <div className="flex items-center gap-1.5">
          <span className="text-xs text-foreground">{cadenceToEnglish(s.cadence_kind, s.cadence)}</span>
          {s.state !== "active" && <Badge tone="neutral">paused</Badge>}
        </div>
      ),
    },
    {
      key: "owner",
      header: "Run as",
      cell: (s) => <Principal id={s.owner} />,
    },
    {
      key: "next_run",
      header: "Next run",
      cell: (s) => (
        <span className="text-xs text-muted">
          {s.state === "active" && s.next_run_ms > 0 ? when(s.next_run_ms) : "Paused"}
        </span>
      ),
    },
    {
      key: "actions",
      header: "",
      align: "right",
      cell: (s) => (
        <div className="flex items-center justify-end gap-1" onClick={(e) => e.stopPropagation()}>
          <Menu>
            <MenuTrigger asChild>
              <Button variant="ghost" size="icon" aria-label={`Actions for ${s.name}`}>
                <MoreHorizontal />
              </Button>
            </MenuTrigger>
            <MenuContent align="end">
              <MenuItem onClick={(e) => void handleRunNow(s, e)}>
                <Play /> Run now
              </MenuItem>
              <MenuItem onClick={() => void handlePauseResume(s)}>
                {s.state === "active" ? "Pause" : "Resume"}
              </MenuItem>
              <MenuItem className="text-danger" onClick={() => void handleDelete(s)}>
                Delete
              </MenuItem>
            </MenuContent>
          </Menu>
        </div>
      ),
    },
  ];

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
      header: "Compute",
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

  const showTwoWaysEmpty =
    !schedulesLoad.loading &&
    !schedulesLoad.error &&
    schedules.length === 0 &&
    !nameFilter.trim();

  return (
    <Body>
      <ObjectHeader
        icon={Briefcase}
        title="Jobs"
        actions={
          <div className="flex flex-wrap items-center gap-2">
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
        <TabsList variant="line">
          <TabsTrigger value="jobs">Jobs</TabsTrigger>
          <TabsTrigger value="runs">Runs</TabsTrigger>
          {pipelinesOffered && <TabsTrigger value="pipelines">Pipelines</TabsTrigger>}
        </TabsList>

        <TabsContent value="jobs" className="mt-4 space-y-4">
          <div className="flex flex-wrap items-center justify-between gap-3">
            <div className="flex flex-wrap items-center gap-2">
              <Segmented
                value={jobsTab}
                onChange={(v) => setJobsTab(v as JobsTabFilter)}
                label="Filter jobs"
                options={[
                  { value: "all", label: "All" },
                  { value: "mine", label: "Mine" },
                  { value: "scheduled", label: "Scheduled" },
                ]}
              />
              <div className="relative w-full sm:w-64">
                <Search className="pointer-events-none absolute left-2.5 top-2 text-muted" aria-hidden />
                <Input
                  value={nameFilter}
                  onChange={(e) => setNameFilter(e.target.value)}
                  placeholder="Filter by name…"
                  className="pl-9 text-xs"
                />
              </div>
            </div>
            <span className="text-xs text-muted">
              {schedulesLoad.loading && !schedulesLoad.data
                ? "Loading…"
                : `${filteredSchedules.length} ${filteredSchedules.length === 1 ? "job" : "jobs"}`}
            </span>
          </div>

          {schedulesLoad.error ? (
            <PageEmpty icon={Briefcase} title="Could not load jobs">
              {schedulesLoad.error.message}
            </PageEmpty>
          ) : showTwoWaysEmpty ? (
            <PageEmpty
              icon={Briefcase}
              title="No jobs yet"
              action={
                <div className="flex flex-wrap items-center justify-center gap-2">
                  <Button variant="primary" onClick={() => go({ screen: "files", ws })}>
                    <FileCode /> Start from a file
                  </Button>
                  <Button variant="secondary" onClick={() => go({ screen: "dashboards", ws, to: "sqllab/" })}>
                    <TerminalSquare /> Start from SQL
                  </Button>
                </div>
              }
            >
              Run or schedule a Python or SQL file from your Workspace, or schedule a query from the SQL editor.
            </PageEmpty>
          ) : (
            <DataTable
              columns={jobColumns}
              rows={filteredSchedules}
              rowKey={(s) => s.id}
              onOpen={(s) => go({ screen: "job", ws, id: s.id })}
              empty={
                schedulesLoad.loading
                  ? "Loading…"
                  : "No matching jobs found."
              }
            />
          )}
        </TabsContent>

        <TabsContent value="runs" className="mt-4 space-y-4">
          {!runsLoad.error && <LastDayStripe runs={allRuns} />}

          <div className="flex flex-wrap items-center gap-2">
            <div className="w-full sm:w-36">
              <Select
                aria-label="Filter by state"
                value={runStateFilter}
                onValueChange={(v) => setRunStateFilter(v as api.RunState | "all")}
                options={[
                  { value: "all", label: "All states" },
                  { value: "succeeded", label: "Succeeded" },
                  { value: "failed", label: "Failed" },
                  { value: "running", label: "Running" },
                  { value: "queued", label: "Queued" },
                  { value: "cancelled", label: "Cancelled" },
                  { value: "timed_out", label: "Timed out" },
                ]}
              />
            </div>
            <div className="w-full sm:w-40">
              <Select
                aria-label="Filter by person"
                value={runPersonFilter}
                onValueChange={setRunPersonFilter}
                options={peopleOptions}
              />
            </div>
            <div className="w-full sm:w-44">
              <Select
                aria-label="Filter by job"
                value={runJobFilter}
                onValueChange={setRunJobFilter}
                options={jobFilterOptions}
              />
            </div>
            <div className="w-full sm:w-36">
              <Select
                aria-label="Filter by time"
                value={runTimeFilter}
                onValueChange={(v) => setRunTimeFilter(v as RunsTimeFilter)}
                options={[
                  { value: "all", label: "All time" },
                  { value: "24h", label: "Last 24 hours" },
                  { value: "7d", label: "Last 7 days" },
                  { value: "30d", label: "Last 30 days" },
                ]}
              />
            </div>
          </div>

          {runsLoad.error ? (
            <PageEmpty icon={Briefcase} title="Could not load runs">
              {runsLoad.error.message}
            </PageEmpty>
          ) : (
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
                runListFilter || runStateFilter !== "all" || runPersonFilter !== "all" || runJobFilter !== "all" || runTimeFilter !== "all"
                  ? "No matching runs."
                  : "No runs yet. A job runs a Python script or SQL statement and saves what it writes."
              }
            />
          )}
        </TabsContent>

        {pipelinesOffered && (
          <TabsContent value="pipelines" className="mt-4">
            <PageEmpty icon={Briefcase} title="Multi-step pipelines live in Workflows">
              DAG workflows with step dependencies (proposal 0009) will appear here once enabled by the server.
            </PageEmpty>
          </TabsContent>
        )}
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

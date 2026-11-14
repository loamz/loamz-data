import { Briefcase, Calendar, Check, Copy, MoreHorizontal, Play, Trash2 } from "lucide-react";
import { useEffect, useState } from "react";
import {
  Badge,
  Body,
  Button,
  DataTable,
  DetailBlock,
  DetailRow,
  Input,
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
  Tooltip,
  TooltipProvider,
  WithRail,
  confirmAction,
  toast,
  type Column,
} from "@/design";
import * as api from "@/api";
import { StateBadge, span } from "@/components/RunBits";
import { Principal } from "@/components/Principal";
import { cadenceToEnglish } from "@/cron";
import { paginateRuns } from "@/pagination";
import { shortId } from "@/kinds";
import { when } from "@/format";
import { useLoad } from "@/hooks";
import { go } from "@/route";

function runBarColor(s: api.RunState): string {
  switch (s) {
    case "succeeded":
      return "bg-emerald-500 hover:bg-emerald-600";
    case "failed":
    case "timed_out":
      return "bg-rose-500 hover:bg-rose-600";
    case "running":
    case "queued":
      return "bg-sky-500 hover:bg-sky-600";
    case "cancelled":
    default:
      return "bg-zinc-400 hover:bg-zinc-500";
  }
}

/**
 * Bar chart showing total duration per run (one bar per run, colored by status).
 */
function DurationBarChart({
  runs,
  onSelectRun,
}: {
  runs: api.Run[];
  onSelectRun?: (r: api.Run) => void;
}) {
  // Display oldest to newest from left to right (up to last 30 runs)
  const displayRuns = [...runs].reverse().slice(-30);
  const maxDuration = Math.max(...displayRuns.map((r) => Math.max(r.run_ms, 0)), 1000);

  return (
    <div className="rounded-lg border border-border bg-card p-4">
      <div className="mb-2 flex items-center justify-between text-xs text-muted">
        <span className="font-medium text-foreground">Duration history</span>
        {displayRuns.length > 0 ? <span>Max: {span(maxDuration)}</span> : <span>0 runs</span>}
      </div>
      {displayRuns.length === 0 ? (
        <div className="flex h-20 items-center justify-center text-xs text-muted">
          No runs recorded yet.
        </div>
      ) : (
        <>
          <TooltipProvider>
            <div className="flex h-24 items-end gap-1.5 overflow-x-auto pt-2 pb-1">
              {displayRuns.map((r) => {
                const ms = Math.max(r.run_ms, 0);
                // Height between 8% and 100%
                const heightPct = Math.max(8, Math.round((ms / maxDuration) * 100));
                const colorClass = runBarColor(r.state);

                const tip = `${r.state.replace("_", " ")} · ${ms > 0 ? span(ms) : "0 s"} · ${when(r.started_ms || r.created_ms)}`;
                return (
                  <Tooltip key={r.id} label={tip}>
                    <button
                      type="button"
                      aria-label={`Run ${shortId(r.id)}: ${r.state}, ${span(ms)}`}
                      onClick={() => onSelectRun?.(r)}
                      style={{ height: `${heightPct}%` }}
                      className={`w-4 min-w-3 shrink-0 rounded-t transition-all ${colorClass}`}
                    />
                  </Tooltip>
                );
              })}
            </div>
          </TooltipProvider>
          <div className="mt-2 flex items-center justify-between text-2xs text-muted">
            <span>Oldest</span>
            <span>{displayRuns.length} runs</span>
            <span>Newest</span>
          </div>
        </>
      )}
    </div>
  );
}

/**
 * Job Detail Page: /jobs/<id>
 * Tabs: Runs and Tasks.
 */
export function JobDetail({
  ws,
  id,
  me,
}: {
  ws: string;
  id: string;
  me?: api.Me | null;
}) {
  const [tab, setTab] = useState<string>("runs");
  const [page, setPage] = useState<number>(1);
  const [startedBefore, setStartedBefore] = useState<string>("");
  const [copiedId, setCopiedId] = useState(false);
  const [starting, setStarting] = useState(false);

  const schedulesLoad = useLoad(() => api.schedules(ws), ws);
  const allRunsLoad = useLoad(() => api.runs(ws, { kind: "job", limit: 200 }), ws);

  const schedule = (schedulesLoad.data ?? []).find((s) => s.id === id);
  const { reload: reloadSchedules } = schedulesLoad;
  const { reload: reloadRuns } = allRunsLoad;

  // Filter runs belonging to this job definition by schedule_id
  const jobRuns = (allRunsLoad.data ?? []).filter((r) => {
    if (!schedule) return false;
    return r.schedule_id === schedule.id;
  });

  const beforeMs = startedBefore ? new Date(startedBefore).getTime() : null;
  const pagination = paginateRuns(jobRuns, {
    page,
    pageSize: 20,
    startedBefore: beforeMs,
  });

  const runColumns: Column<api.Run>[] = [
    {
      key: "created_ms",
      header: "Start time",
      cell: (r) => when(r.started_ms || r.created_ms),
    },
    {
      key: "id",
      header: "Run ID",
      cell: (r) => (
        <span className="font-mono text-xs text-accent hover:underline">
          {shortId(r.id)}
        </span>
      ),
    },
    {
      key: "launched",
      header: "Launched",
      cell: (r) => (
        <span className="text-xs text-muted capitalize">{r.launched ?? "manual"}</span>
      ),
    },
    {
      key: "duration",
      header: "Duration",
      align: "right",
      cell: (r) => (r.run_ms >= 0 ? span(r.run_ms) : ""),
    },
    {
      key: "state",
      header: "Status",
      cell: (r) => <StateBadge state={r.state} />,
    },
    {
      key: "error",
      header: "Error",
      width: "fill",
      cell: (r) =>
        r.error ? (
          <span className="line-clamp-1 text-xs text-danger" title={r.error}>
            {r.error}
          </span>
        ) : (
          ""
        ),
    },
  ];

  const handleRunNow = async () => {
    if (!schedule) return;
    setStarting(true);
    try {
      await api.runSchedule(ws, schedule.id);
      toast.success("Job run requested");
      reloadRuns();
    } catch (err) {
      const status = (err as any)?.status;
      if (status === 409 || (err as Error)?.message?.includes("409") || (err as Error)?.message?.includes("already waiting")) {
        toast.error("A run of this schedule is already waiting");
      } else {
        toast.error("Could not run job", (err as Error).message);
      }
    } finally {
      setStarting(false);
    }
  };

  const handlePauseResume = async () => {
    if (!schedule) return;
    try {
      if (schedule.state === "active") {
        await api.pauseSchedule(ws, schedule.id);
        toast.success("Schedule paused");
      } else {
        await api.resumeSchedule(ws, schedule.id);
        toast.success("Schedule resumed");
      }
      reloadSchedules();
    } catch (err) {
      toast.error("Could not update schedule", (err as Error).message);
    }
  };

  const handleDelete = async () => {
    if (!schedule) return;
    const ok = await confirmAction({
      title: "Delete schedule?",
      description: `Delete "${schedule.name}"? It will no longer run automatically.`,
      confirmLabel: "Delete",
      danger: true,
    });
    if (!ok) return;
    try {
      await api.deleteSchedule(ws, schedule.id);
      toast.success("Schedule deleted");
      go({ screen: "jobs", ws });
    } catch (err) {
      toast.error("Could not delete schedule", (err as Error).message);
    }
  };

  if (schedulesLoad.loading && !schedulesLoad.data) {
    return (
      <Body>
        <p className="text-sm text-muted">Loading job details…</p>
      </Body>
    );
  }

  if (!schedule) {
    return (
      <Page title="Job not found" onBack={() => go({ screen: "jobs", ws })}>
        <PageEmpty icon={Briefcase} title="This job doesn't exist, or you cannot see it">
          The schedule definition may have been removed or you do not have permission.
        </PageEmpty>
      </Page>
    );
  }

  const rail = (
    <>
      <DetailBlock title="Job details">
        <DetailRow label="ID">
          <div className="flex items-center gap-1.5 font-mono text-xs">
            <span>{shortId(schedule.id)}</span>
            <Button
              variant="ghost"
              size="icon"
              className="h-5 w-5 text-muted hover:text-foreground"
              onClick={() => {
                navigator.clipboard.writeText(schedule.id);
                setCopiedId(true);
                setTimeout(() => setCopiedId(false), 2000);
              }}
              title="Copy ID"
            >
              {copiedId ? <Check className="h-3 w-3 text-emerald-500" /> : <Copy className="h-3 w-3" />}
            </Button>
          </div>
        </DetailRow>
        {schedule.definition && (
          <DetailRow label="Runs">
            <span className="text-sm">
              {schedule.definition.kind === "sql"
                ? "a SQL statement"
                : schedule.definition.kind === "job"
                ? schedule.definition.file?.path ?? "a Python script"
                : schedule.definition.kind === "ingest"
                ? `ingest into ${(schedule.definition.ingest ?? schedule.definition).target ?? "a table"}`
                : "table maintenance"}
            </span>
          </DetailRow>
        )}
        <DetailRow label="Run as">
          <Principal id={schedule.owner} />
        </DetailRow>
        <DetailRow label="Description">
          <span className="text-sm text-muted">
            {schedule.description || "—"}
          </span>
        </DetailRow>
      </DetailBlock>

      <DetailBlock title="Schedules & triggers">
        <DetailRow label="Cadence">
          <span className="text-sm">
            {cadenceToEnglish(schedule.cadence_kind, schedule.cadence)}
          </span>
        </DetailRow>
        <DetailRow label="State">
          <Badge tone={schedule.state === "active" ? "success" : "neutral"}>
            {schedule.state}
          </Badge>
        </DetailRow>
        {schedule.state === "active" && schedule.next_run_ms > 0 && (
          <DetailRow label="Next run">
            <span className="text-sm">{when(schedule.next_run_ms)}</span>
          </DetailRow>
        )}
        {schedule.last_error && (
          <DetailRow label="Error">
            <span className="text-xs text-danger">{schedule.last_error}</span>
          </DetailRow>
        )}
        <div className="mt-2 flex gap-2">
          <Button variant="secondary" size="sm" onClick={handlePauseResume}>
            {schedule.state === "active" ? "Pause" : "Resume"}
          </Button>
        </div>
      </DetailBlock>

      <DetailBlock title="Tags">
        <p className="text-xs text-muted">
          {schedule.tags && schedule.tags.length > 0 ? schedule.tags.join(", ") : "—"}
        </p>
      </DetailBlock>
    </>
  );

  return (
    <Body>
      <ObjectHeader
        crumbs={[{ label: "Jobs", onClick: () => go({ screen: "jobs", ws }) }]}
        icon={Briefcase}
        title={schedule.name}
        actions={
          <div className="flex items-center gap-2">
            <Button variant="primary" disabled={starting} onClick={handleRunNow}>
              <Play className="h-4 w-4" /> Run now
            </Button>
            <Menu>
              <MenuTrigger asChild>
                <Button variant="secondary" size="icon" aria-label="More actions">
                  <MoreHorizontal className="h-4 w-4" />
                </Button>
              </MenuTrigger>
              <MenuContent align="end">
                <MenuItem onClick={handlePauseResume}>
                  {schedule.state === "active" ? "Pause schedule" : "Resume schedule"}
                </MenuItem>
                <MenuItem className="text-danger" onClick={handleDelete}>
                  Delete schedule
                </MenuItem>
              </MenuContent>
            </Menu>
          </div>
        }
      />

      <Tabs value={tab} onValueChange={setTab}>
        <TabsList>
          <TabsTrigger value="runs">Runs</TabsTrigger>
          <TabsTrigger value="tasks">Tasks</TabsTrigger>
        </TabsList>

        <TabsContent value="runs" className="mt-4">
          <WithRail rail={rail}>
            <div className="flex flex-col gap-4">
              <DurationBarChart
                runs={jobRuns}
                onSelectRun={(r) => go({ screen: "run", ws, id: r.id })}
              />

              <div className="flex flex-wrap items-center justify-between gap-2">
                <div className="flex items-center gap-2">
                  <span className="text-xs text-muted">Started before:</span>
                  <Input
                    type="date"
                    value={startedBefore}
                    onChange={(e) => {
                      setStartedBefore(e.target.value);
                      setPage(1);
                    }}
                    className="h-8 w-44 text-xs"
                  />
                  {startedBefore && (
                    <Button
                      variant="ghost"
                      size="sm"
                      onClick={() => {
                        setStartedBefore("");
                        setPage(1);
                      }}
                    >
                      Clear
                    </Button>
                  )}
                </div>
                <div className="text-xs text-muted">
                  Page {pagination.page} of {pagination.totalPages} ({pagination.totalItems} runs)
                </div>
              </div>

              <DataTable
                columns={runColumns}
                rows={pagination.items}
                rowKey={(r) => r.id}
                onOpen={(r) => go({ screen: "run", ws, id: r.id })}
                empty={jobRuns.length === 0 ? "No runs for this job yet." : "No runs match the filter."}
              />

              {pagination.totalPages > 1 && (
                <div className="flex items-center justify-end gap-2 pt-2">
                  <Button
                    variant="secondary"
                    size="sm"
                    disabled={!pagination.hasPrev}
                    onClick={() => setPage((p) => Math.max(1, p - 1))}
                  >
                    Previous
                  </Button>
                  <Button
                    variant="secondary"
                    size="sm"
                    disabled={!pagination.hasNext}
                    onClick={() => setPage((p) => p + 1)}
                  >
                    Next
                  </Button>
                </div>
              )}
            </div>
          </WithRail>
        </TabsContent>

        <TabsContent value="tasks" className="mt-4">
          <div className="rounded-lg border border-border bg-card p-4 space-y-4">
            {schedule.definition?.kind === "job" && (
              <>
                <div>
                  <h2 className="text-sm font-semibold">Task 1: Python script</h2>
                  <p className="text-xs text-muted">Read-only view of the code executed by this job.</p>
                </div>
                <pre className="scroll-area max-h-96 whitespace-pre-wrap break-words rounded-md border border-border bg-background/50 p-3 font-mono text-xs text-foreground">
                  {schedule.definition.script}
                </pre>
              </>
            )}
            {schedule.definition?.kind === "sql" && (
              <>
                <div>
                  <h2 className="text-sm font-semibold">Task 1: SQL statement</h2>
                  <p className="text-xs text-muted">Read-only view of the statement executed by this job.</p>
                </div>
                <pre className="scroll-area max-h-96 whitespace-pre-wrap break-words rounded-md border border-border bg-background/50 p-3 font-mono text-xs text-foreground">
                  {schedule.definition.sql}
                </pre>
              </>
            )}
            {schedule.definition?.kind === "maintenance" && (
              <>
                <div>
                  <h2 className="text-sm font-semibold">Task 1: Table maintenance</h2>
                  <p className="text-xs text-muted">Automated table compaction and snapshot expiration.</p>
                </div>
                <p className="text-xs text-foreground">
                  Performs automated table maintenance on the configured table target.
                </p>
              </>
            )}
            {!schedule.definition && (
              <p className="text-xs text-muted">No task definition available for this job.</p>
            )}
          </div>
        </TabsContent>
      </Tabs>
    </Body>
  );
}

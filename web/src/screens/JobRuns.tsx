import { Briefcase, Plus, Search, Upload } from "lucide-react";
import { useEffect, useMemo, useState } from "react";
import { Body, Button, Input, ObjectHeader, PageEmpty, Select, toast } from "@/design";
import * as api from "@/api";
import { IngestWizard } from "@/components/IngestWizard";
import { NewJob } from "@/components/NewJob";
import { Principal } from "@/components/Principal";
import { StateBadge, span } from "@/components/RunBits";
import { filterRuns, summarizeLast24h, type RunsTimeFilter } from "@/jobRuns";
import { when } from "@/format";
import { useLoad } from "@/hooks";
import { go } from "@/route";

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
            <span className="h-2 w-2 rounded-[2px] bg-emerald-500" />
            {summary.succeeded} succeeded
          </span>
          <span className="inline-flex items-center gap-1.5">
            <span className="h-2 w-2 rounded-[2px] bg-rose-500" />
            {summary.failed} failed
          </span>
          <span className="inline-flex items-center gap-1.5">
            <span className="h-2 w-2 rounded-[2px] bg-sky-500" />
            {summary.running} running
          </span>
          {summary.cancelled > 0 && (
            <span className="inline-flex items-center gap-1.5">
              <span className="h-2 w-2 rounded-[2px] bg-zinc-400" />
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

/** Every job run in the workspace: what pipeline steps made and what a person started once. Scheduled work lives in Pipelines. */
export function JobRuns({ ws }: { ws: string }) {
  const [creating, setCreating] = useState(false);
  const [ingesting, setIngesting] = useState(false);
  const [runListFilter, setRunListFilter] = useState("");
  const [runStateFilter, setRunStateFilter] = useState<api.RunState | "all">("all");
  const [runPersonFilter, setRunPersonFilter] = useState<string>("all");
  const [runTimeFilter, setRunTimeFilter] = useState<RunsTimeFilter>("all");

  const runsLoad = useLoad(() => api.runs(ws, { kind: "job", limit: 200 }), ws);
  const computesLoad = useLoad(() => api.computeTargets(ws), ws);
  const allRuns = runsLoad.data ?? [];
  const live = allRuns.some(api.isRunning);
  const { reload: reloadRuns } = runsLoad;

  useEffect(() => {
    if (!live) return;
    const t = setInterval(reloadRuns, 2500);
    return () => clearInterval(t);
  }, [live, reloadRuns]);

  const peopleOptions = useMemo(() => {
    const set = new Set<string>();
    for (const r of allRuns) {
      if (r.requested_by) set.add(r.requested_by);
    }
    return [{ value: "all", label: "Anyone" }, ...[...set].sort().map((p) => ({ value: p, label: p }))];
  }, [allRuns]);

  const flatRuns = useMemo(
    () => filterRuns(allRuns, { text: runListFilter, state: runStateFilter, person: runPersonFilter, time: runTimeFilter }),
    [allRuns, runListFilter, runStateFilter, runPersonFilter, runTimeFilter],
  );

  return (
    <Body>
      <ObjectHeader
        icon={Briefcase}
        title="Runs"
        actions={
          <div className="flex flex-wrap items-center gap-2">
            <Button variant="secondary" onClick={() => setIngesting(true)}>
              <Upload className="size-4" /> Ingest data
            </Button>
            <Button variant="primary" onClick={() => setCreating(true)}>
              <Plus className="size-4" /> New job
            </Button>
          </div>
        }
      />

      <div className="loamz-fade mt-2 space-y-4">
          {!runsLoad.error && <LastDayStripe runs={allRuns} />}

          <div className="flex flex-wrap items-center justify-between gap-2">
            <div className="flex flex-wrap items-center gap-2">
              <div className="relative w-full sm:w-56">
                <Search className="pointer-events-none absolute left-2.5 top-1/2 size-4 -translate-y-1/2 text-muted" aria-hidden />
                <Input
                  value={runListFilter}
                  onChange={(e) => setRunListFilter(e.target.value)}
                  placeholder="Filter runs…"
                  className="pl-9 text-xs"
                />
              </div>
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
            <span className="text-xs text-muted">
              {runsLoad.loading && !runsLoad.data
                ? "Loading…"
                : `${flatRuns.length} ${flatRuns.length === 1 ? "run" : "runs"}`}
            </span>
          </div>

          {runsLoad.error ? (
            <PageEmpty icon={Briefcase} title="Could not load runs">
              {runsLoad.error.message}
            </PageEmpty>
          ) : flatRuns.length === 0 ? (
            <div className="py-10 text-center text-sm text-muted">
              {runListFilter || runStateFilter !== "all" || runPersonFilter !== "all" || runTimeFilter !== "all"
                ? "No matching runs."
                : "No runs yet. Pipeline steps and one-off jobs show here."}
            </div>
          ) : (
            <div className="w-full overflow-x-auto">
              <table className="w-full border-collapse text-left text-sm">
                <thead>
                  <tr className="border-b border-border text-xs font-medium text-muted">
                    <th className="py-2.5 pr-4 font-medium">Status</th>
                    <th className="py-2.5 pr-4 font-medium">What ran</th>
                    <th className="py-2.5 pr-4 font-medium">By</th>
                    <th className="py-2.5 pr-4 font-medium">Compute</th>
                    <th className="py-2.5 pr-4 font-medium">Started</th>
                    <th className="py-2.5 text-right font-medium">Duration</th>
                  </tr>
                </thead>
                <tbody className="divide-y divide-border">
                  {flatRuns.map((r) => (
                    <tr
                      key={r.id}
                      onClick={() => go({ screen: "run", ws, id: r.id })}
                      className="cursor-pointer transition-colors hover:bg-card-hover/60"
                    >
                      <td className="py-3 pr-4 whitespace-nowrap">
                        <StateBadge state={r.state} />
                      </td>
                      <td className="py-3 pr-4">
                        <span className="font-medium text-foreground">{r.title}</span>
                      </td>
                      <td className="py-3 pr-4 whitespace-nowrap">
                        <Principal id={r.requested_by.includes(":") ? r.requested_by : `user:${r.requested_by}`} />
                      </td>
                      <td className="py-3 pr-4 whitespace-nowrap text-xs text-muted">
                        {computesLoad.data?.find((c) => c.id === r.target_id)?.name ?? "removed"}
                      </td>
                      <td className="py-3 pr-4 whitespace-nowrap text-xs text-muted">
                        {when(r.created_ms)}
                      </td>
                      <td className="py-3 text-right whitespace-nowrap text-xs text-muted">
                        {r.run_ms >= 0 ? span(r.run_ms) : "—"}
                      </td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          )}
      </div>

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
      <IngestWizard ws={ws} open={ingesting} onOpenChange={setIngesting} onSuccess={reloadRuns} />
    </Body>
  );
}

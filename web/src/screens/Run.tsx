import { Briefcase, Database, FileCode, RotateCw } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { Body, Button, ObjectHeader, Page, PageEmpty, WithRail, toast } from "@/design";
import * as api from "@/api";
import { ResultGrid } from "@/components/ResultGrid";
import { RestrictedOutput, RunFacts, StateBadge, StopButton, Text, failureHeadline, span, useRun } from "@/components/RunBits";
import { isImportJob, parseImportJob } from "@/jobRuns";
import { when } from "@/format";
import { useLoad } from "@/hooks";
import { go } from "@/route";

function firstErrorLine(stderr?: string, error?: string): string {
  const headline = stderr ? failureHeadline(stderr) : null;
  if (headline) {
    return headline.split("\n")[0]?.trim() || headline;
  }
  if (stderr) {
    const first = stderr
      .split("\n")
      .map((l) => l.trim())
      .find(Boolean);
    if (first) return first;
  }
  return error || "The run failed.";
}

function RunTimeline({ run }: { run: api.Run }) {
  const isActive = api.isRunning(run);
  return (
    <div className="grid grid-cols-1 gap-3 rounded-lg border border-border bg-card p-3 sm:grid-cols-3">
      <div className="space-y-0.5">
        <p className="text-2xs font-medium uppercase tracking-wide text-muted">Queued</p>
        <p className="text-xs font-medium text-foreground">{when(run.created_ms)}</p>
        <p className="text-2xs text-muted">
          {run.queued_ms >= 0 ? `Waited ${span(run.queued_ms)}` : run.state === "queued" ? "Waiting for compute…" : "—"}
        </p>
      </div>
      <div className="space-y-0.5">
        <p className="text-2xs font-medium uppercase tracking-wide text-muted">Started</p>
        <p className="text-xs font-medium text-foreground">
          {run.started_ms > 0 ? when(run.started_ms) : "Pending"}
        </p>
        <p className="text-2xs text-muted">
          {run.run_ms >= 0 ? `Ran ${span(run.run_ms)}` : run.state === "running" ? "Running…" : "—"}
        </p>
      </div>
      <div className="space-y-0.5">
        <p className="text-2xs font-medium uppercase tracking-wide text-muted">Finished</p>
        <div className="flex items-center gap-2">
          <p className="text-xs font-medium text-foreground">
            {run.finished_ms > 0 ? when(run.finished_ms) : isActive ? "In progress" : "—"}
          </p>
          <StateBadge state={run.state} />
        </div>
        <p className="text-2xs text-muted">
          {run.finished_ms > 0 ? `Exit ${run.exit_code}` : isActive ? "Active" : "—"}
        </p>
      </div>
    </div>
  );
}

/** One run on a page of its own: how it went, what it printed, and what it was asked to do. */
export function Run({ ws, id }: { ws: string; id: string }) {
  const [showScript, setShowScript] = useState(false);
  const [followLogs, setFollowLogs] = useState(true);
  const [rerunning, setRerunning] = useState(false);
  const logContainerRef = useRef<HTMLPreElement | null>(null);

  const run = useRun(ws, id);
  const computes = useLoad(() => api.computeTargets(ws), ws);
  const r = run.data;

  const scheduleLoad = useLoad(
    () => (r?.schedule_id ? api.schedule(ws, r.schedule_id).catch(() => null) : Promise.resolve(null)),
    `${ws}/${r?.schedule_id ?? "-"}`,
  );

  useEffect(() => {
    if (!followLogs || !r || !api.isRunning(r)) return;
    const el = logContainerRef.current;
    if (el) {
      el.scrollTop = el.scrollHeight;
    }
  }, [followLogs, r?.stdout, r?.stderr, r?.state, r]);

  if (run.error && !r) {
    return (
      <Page title="Not found" onBack={() => go({ screen: "pipelines", ws })}>
        <PageEmpty icon={Database} title="This run isn't here, or you can't see it">
          {run.error.message}
        </PageEmpty>
      </Page>
    );
  }
  if (!r) return <Body><p className="text-sm text-muted">Loading…</p></Body>;

  const crumbs = r.schedule_id
    ? [
        { label: "Pipelines", onClick: () => go({ screen: "pipelines", ws }) },
        { label: scheduleLoad.data?.name ?? "Job", onClick: () => go({ screen: "job", ws, id: r.schedule_id! }) },
      ]
    : r.kind === "job"
      ? [{ label: "Pipelines", onClick: () => (window.history.length > 1 ? history.back() : go({ screen: "pipelines", ws })) }]
      : [{ label: "Analytics", onClick: () => go({ screen: "dashboards", ws, to: "sqllab/" }) }];

  const isImport = isImportJob(r.spec?.script);
  const importInfo = isImport ? parseImportJob(r.spec?.script ?? "", r.stdout, r.title) : null;
  const scheduleFile =
    scheduleLoad.data?.definition?.kind === "job" ? scheduleLoad.data.definition.file : undefined;
  const fileLabel = scheduleFile?.path ?? (/\.(py|sql)$/i.test(r.title) ? r.title : undefined);

  const canRunAgain = Boolean(
    !api.isRunning(r) &&
      (r.schedule_id || (r.kind === "sql" && r.spec?.sql) || (r.kind === "job" && r.spec?.script)),
  );

  const handleRunAgain = async () => {
    setRerunning(true);
    try {
      if (r.schedule_id) {
        await api.runSchedule(ws, r.schedule_id);
        toast.success("Job run requested");
        go({ screen: "job", ws, id: r.schedule_id });
      } else if (r.kind === "sql" && r.spec?.sql) {
        const next = await api.runStatement(ws, r.spec.sql, 1000, Math.min(r.spec.timeout_s ?? 30, 60));
        toast.success("Query started");
        go({ screen: "run", ws, id: next.id });
      } else if (r.kind === "job" && r.spec?.script) {
        const next = await api.submitJob(ws, {
          title: r.title,
          script: r.spec.script,
          inputs: r.spec.inputs?.map((i) => i.id),
          output: r.spec.output,
          timeout_s: r.spec.timeout_s,
        });
        toast.success("Job started");
        go({ screen: "run", ws, id: next.id });
      }
    } catch (err) {
      toast.error("Could not run again", (err as Error).message);
    } finally {
      setRerunning(false);
    }
  };

  return (
    <Body>
      <ObjectHeader
        crumbs={crumbs}
        icon={Briefcase}
        title={r.title}
        actions={
          <div className="flex flex-wrap items-center gap-2">
            <StopButton ws={ws} run={r} onStopped={run.reload} />
            {canRunAgain && (
              <Button variant="primary" size="sm" disabled={rerunning} onClick={() => void handleRunAgain()}>
                <RotateCw /> Run again
              </Button>
            )}
          </div>
        }
      />
      <WithRail rail={<RunFacts run={r} computeName={(t) => computes.data?.find((c) => c.id === t)?.name ?? "removed"} />}>
        <div className="flex flex-col gap-3">
          <RunTimeline run={r} />

          <RestrictedOutput run={r} />

          {r.state === "failed" && (
            <div className="rounded-lg border border-danger/40 bg-danger/10 p-3 space-y-1.5">
              <div className="flex flex-wrap items-center justify-between gap-2">
                <p className="text-xs font-semibold uppercase tracking-wide text-danger">Why it failed</p>
                {fileLabel && (
                  <button
                    type="button"
                    onClick={() => go({ screen: "files", ws })}
                    className="inline-flex cursor-pointer items-center gap-1 text-xs text-accent hover:underline"
                  >
                    <FileCode /> {fileLabel}
                  </button>
                )}
              </div>
              <p className="whitespace-pre-wrap font-mono text-sm text-foreground">
                {firstErrorLine(r.stderr, r.error)}
              </p>
              {r.error && r.error !== firstErrorLine(r.stderr, r.error) && (
                <p className="text-xs text-muted">{r.error}</p>
              )}
              {/does not exist/.test(r.stderr ?? "") && (
                <p className="text-xs text-muted">Tables are read by their full name: catalog.schema.table.</p>
              )}
            </div>
          )}

          {r.state !== "failed" && r.error && (
            <p className="whitespace-pre-wrap text-sm text-danger">{r.error}</p>
          )}

          {r.kind === "job" && r.state === "succeeded" && r.result_access !== "restricted" && r.spec?.output && (
            <p className="text-sm text-muted">
              Its files are in the output volume, under <span className="font-mono">runs/{r.id}/</span>.
            </p>
          )}

          {r.result && r.result_access !== "restricted" && (
            <div className="max-h-96 overflow-hidden rounded-lg border border-border bg-card">
              <ResultGrid result={r.result} elapsed={r.run_ms >= 0 ? span(r.run_ms) : undefined} />
            </div>
          )}

          {(r.stdout || api.isRunning(r)) && r.result_access !== "restricted" && (
            <section className="flex flex-col gap-1.5">
              <div className="flex items-center justify-between gap-2">
                <h2 className="text-sm font-semibold">Output</h2>
                {api.isRunning(r) && (
                  <Button variant="ghost" size="sm" onClick={() => setFollowLogs((f) => !f)}>
                    {followLogs ? "Following logs" : "Follow logs"}
                  </Button>
                )}
              </div>
              <pre
                ref={logContainerRef}
                className="scroll-area max-h-80 whitespace-pre-wrap break-words rounded-md border border-border bg-background/50 p-3 font-mono text-xs text-foreground"
              >
                {r.stdout?.trim() ? r.stdout : api.isRunning(r) ? "Waiting for output…" : ""}
              </pre>
            </section>
          )}

          {r.stderr ? (
            r.state === "failed" && failureHeadline(r.stderr) ? (
              <details className="rounded-lg border border-border bg-card">
                <summary className="cursor-pointer px-3 py-2 text-sm font-semibold">Full error output</summary>
                <Text title="" text={r.stderr} danger />
              </details>
            ) : (
              <Text title="Errors" text={r.stderr} danger />
            )
          ) : null}

          {r.kind === "job" && (
            isImport && importInfo ? (
              <div className="rounded-lg border border-border bg-card p-4 space-y-3">
                <h2 className="text-sm font-semibold">File import</h2>
                <dl className="grid grid-cols-1 gap-x-4 gap-y-2 sm:grid-cols-2 text-xs">
                  <div>
                    <dt className="text-muted">Imported</dt>
                    <dd className="font-medium text-foreground">
                      {importInfo.format ? importInfo.format.toUpperCase() : "File"}
                      {importInfo.mode ? ` (${importInfo.mode})` : ""}
                    </dd>
                  </div>
                  <div>
                    <dt className="text-muted">Source file</dt>
                    <dd className="font-mono text-foreground break-all">{importInfo.source || "—"}</dd>
                  </div>
                  <div>
                    <dt className="text-muted">Target table</dt>
                    <dd className="font-mono text-accent">{importInfo.target || "—"}</dd>
                  </div>
                  <div>
                    <dt className="text-muted">Rows imported</dt>
                    <dd className="font-medium text-foreground">
                      {importInfo.rows !== null ? importInfo.rows.toLocaleString() : "—"}
                    </dd>
                  </div>
                </dl>
                <div className="pt-2 border-t border-border">
                  <button
                    type="button"
                    className="text-xs text-accent hover:underline cursor-pointer focus:outline-none"
                    onClick={() => setShowScript((s) => !s)}
                  >
                    {showScript ? "Hide script" : "Show script"}
                  </button>
                </div>
                {showScript && <Text title="Script" text={r.spec?.script ?? ""} />}
              </div>
            ) : (
              <Text title="Script" text={r.spec?.script ?? ""} />
            )
          )}
          {r.kind === "sql" && <Text title="Statement" text={r.spec?.sql ?? ""} />}
        </div>
      </WithRail>
    </Body>
  );
}

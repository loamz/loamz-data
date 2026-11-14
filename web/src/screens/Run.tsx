import { Briefcase, Database } from "lucide-react";
import { useState } from "react";
import { Body, ObjectHeader, Page, PageEmpty, WithRail } from "@/design";
import * as api from "@/api";
import { RestrictedOutput, RunFacts, StopButton, Text, failureHeadline, useRun } from "@/components/RunBits";
import { isImportJob, parseImportJob } from "@/jobRuns";
import { useLoad } from "@/hooks";
import { go } from "@/route";

/** One run on a page of its own: how it went, what it printed, and what it was asked to do. */
export function Run({ ws, id }: { ws: string; id: string }) {
  const [showScript, setShowScript] = useState(false);
  const run = useRun(ws, id);
  const computes = useLoad(() => api.computeTargets(ws), ws);
  const r = run.data;

  const scheduleLoad = useLoad(
    () => (r?.schedule_id ? api.schedule(ws, r.schedule_id).catch(() => null) : Promise.resolve(null)),
    `${ws}/${r?.schedule_id ?? "-"}`
  );

  if (run.error && !r) {
    return (
      <Page title="Not found" onBack={() => go({ screen: "jobs", ws })}>
        <PageEmpty icon={Database} title="This run isn't here, or you can't see it">{run.error.message}</PageEmpty>
      </Page>
    );
  }
  if (!r) return <Body><p className="text-sm text-muted">Loading…</p></Body>;

  const back = r.kind === "job" ? { label: "Runs", to: "runs" as const } : { label: "Query history", to: "history" as const };
  const crumbs = r.schedule_id
    ? [
        { label: "Jobs", onClick: () => go({ screen: "jobs", ws }) },
        { label: scheduleLoad.data?.name ?? "Job", onClick: () => go({ screen: "job", ws, id: r.schedule_id! }) },
      ]
    : [{ label: back.label, onClick: () => go({ screen: back.to, ws }) }];

  const isImport = isImportJob(r.spec?.script);
  const importInfo = isImport ? parseImportJob(r.spec?.script ?? "", r.stdout, r.title) : null;

  return (
    <Body>
      <ObjectHeader
        crumbs={crumbs}
        icon={Briefcase}
        title={r.title}
        actions={<StopButton ws={ws} run={r} onStopped={run.reload} />}
      />
      <WithRail rail={<RunFacts run={r} computeName={(t) => computes.data?.find((c) => c.id === t)?.name ?? "removed"} />}>
        <div className="flex flex-col gap-3">
          <RestrictedOutput run={r} />
          {r.state === "failed" && (
            <div className="rounded-lg border border-danger/40 bg-danger/10 p-3">
              <p className="text-xs font-semibold uppercase tracking-wide text-danger">Why it failed</p>
              <p className="mt-1 whitespace-pre-wrap font-mono text-sm text-foreground">{failureHeadline(r.stderr ?? "") ?? r.error}</p>
              {failureHeadline(r.stderr ?? "") && r.error && <p className="mt-1 text-xs text-muted">{r.error}</p>}
              {/does not exist/.test(r.stderr ?? "") && <p className="mt-2 text-xs text-muted">Tables are read by their full name: catalog.schema.table.</p>}
            </div>
          )}
          {r.state !== "failed" && r.error && <p className="whitespace-pre-wrap text-sm text-danger">{r.error}</p>}
          {r.kind === "job" && r.state === "succeeded" && r.result_access !== "restricted" && <p className="text-sm text-muted">Its files are in the output volume, under <span className="font-mono">runs/{r.id}/</span>.</p>}
          <Text title="Output" text={r.stdout ?? ""} />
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

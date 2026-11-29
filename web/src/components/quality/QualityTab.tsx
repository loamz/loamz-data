import { useState } from "react";
import {
  CheckCircle2,
  XCircle,
  AlertTriangle,
  Clock,
  Workflow,
  TerminalSquare,
  ShieldCheck,
  ChevronDown,
  ChevronRight,
  ExternalLink,
  RotateCw,
} from "lucide-react";
import { Badge, Button, DataTable, PageEmpty, type Column } from "@/design";
import * as api from "@/api";
import { useLoad } from "@/hooks";
import { when } from "@/format";
import { go } from "@/route";
import { QualityTrend } from "./QualityTrend";

export function QualityTab({
  ws,
  tableId,
  tableName,
}: {
  ws: string;
  tableId: string;
  tableName: string;
}) {
  const [expandedCheck, setExpandedCheck] = useState<string | null>(null);

  const qualityLoad = useLoad(
    () => api.getTableQuality(ws, tableId),
    `${ws}/tables/${tableId}/quality`,
  );

  if (qualityLoad.loading && !qualityLoad.data) {
    return (
      <div className="flex h-48 items-center justify-center text-xs text-muted">
        <div className="flex items-center gap-2">
          <RotateCw className="size-4 animate-spin text-muted" />
          <span>Loading data quality checks…</span>
        </div>
      </div>
    );
  }

  if (qualityLoad.error) {
    const is404 =
      qualityLoad.error.message.includes("404") ||
      qualityLoad.error.message.includes("not found");

    if (is404) {
      return (
        <PageEmpty
          icon={ShieldCheck}
          title="Quality results unavailable"
        >
          You don't have access to quality checks for this table, or this table was not found.
        </PageEmpty>
      );
    }

    return (
      <PageEmpty
        icon={AlertTriangle}
        title="Could not load quality checks"
        action={
          <Button variant="secondary" onClick={() => qualityLoad.reload()}>
            Retry
          </Button>
        }
      >
        {qualityLoad.error.message}
      </PageEmpty>
    );
  }

  const data = qualityLoad.data;
  const checks = data?.checks ?? [];
  const history = data?.history ?? [];

  // Empty state explaining checks are pipeline steps
  if (checks.length === 0) {
    return (
      <div className="space-y-6">
        <PageEmpty
          icon={ShieldCheck}
          title={`No quality checks on ${tableName}`}
          action={
            <Button
              variant="primary"
              onClick={() => go({ screen: "pipelines", ws })}
            >
              <Workflow /> Open pipelines
            </Button>
          }
        >
          Quality checks are pipeline steps (<span className="font-mono text-foreground">kind: check</span>) that query tables and validate expectations like row counts, non-null constraints, or range rules.
        </PageEmpty>

        <div className="rounded-xl border border-border bg-card p-4">
          <h4 className="text-xs font-semibold uppercase tracking-wider text-muted">
            How quality checks work
          </h4>
          <p className="mt-1 text-xs text-foreground">
            Add a <span className="font-mono font-medium">check</span> step to any pipeline definition targeting this table:
          </p>
          <pre className="mt-3 overflow-x-auto rounded-lg bg-background p-3 font-mono text-2xs text-foreground">
{`- id: check_no_nulls
  kind: check
  sql: SELECT count(*) AS bad FROM ${tableName} WHERE id IS NULL
  expect:
    column: bad
    op: "=="
    value: 0
  on_fail: fail  # or warn`}
          </pre>
        </div>
      </div>
    );
  }

  // Summary counts
  let passing = 0;
  let failing = 0;
  let warning = 0;
  let pending = 0;

  for (const c of checks) {
    if (!c.latest) {
      pending++;
    } else if (c.latest.passed) {
      passing++;
    } else if (c.on_fail === "warn") {
      warning++;
    } else {
      failing++;
    }
  }

  const columns: Column<api.QualityCheckItem>[] = [
    {
      key: "status",
      header: "Status",
      width: 14,
      cell: (c) => {
        if (!c.latest) {
          return (
            <Badge tone="neutral" className="inline-flex items-center gap-1">
              <Clock className="size-3" /> Pending
            </Badge>
          );
        }
        if (c.latest.passed) {
          return (
            <Badge tone="success" className="inline-flex items-center gap-1">
              <CheckCircle2 className="size-3" /> Pass
            </Badge>
          );
        }
        if (c.on_fail === "warn") {
          return (
            <Badge tone="warning" className="inline-flex items-center gap-1">
              <AlertTriangle className="size-3" /> Warn
            </Badge>
          );
        }
        return (
          <Badge tone="danger" className="inline-flex items-center gap-1">
            <XCircle className="size-3" /> Fail
          </Badge>
        );
      },
    },
    {
      key: "step",
      header: "Check",
      width: "fill",
      cell: (c) => {
        const isExpanded = expandedCheck === `${c.pipeline_id}/${c.step_id}`;
        return (
          <div className="flex flex-col gap-0.5">
            <button
              type="button"
              onClick={() =>
                setExpandedCheck(isExpanded ? null : `${c.pipeline_id}/${c.step_id}`)
              }
              className="group flex cursor-pointer items-center gap-1.5 text-left text-xs font-medium text-foreground"
            >
              {isExpanded ? (
                <ChevronDown className="size-4 text-muted group-hover:text-foreground" />
              ) : (
                <ChevronRight className="size-4 text-muted group-hover:text-foreground" />
              )}
              <span className="font-mono">{c.step_id}</span>
            </button>
            <span className="pl-4 font-mono text-2xs text-muted">
              {c.expect.column} {c.expect.op} {c.expect.value}
            </span>
          </div>
        );
      },
    },
    {
      key: "value",
      header: "Value",
      align: "right",
      width: 12,
      cell: (c) => (
        <span className="font-mono text-xs text-foreground">
          {c.latest?.value ?? "—"}
        </span>
      ),
    },
    {
      key: "trend",
      header: "Trend",
      width: 18,
      cell: (c) => {
        const checkHist = history.filter(
          (h) => h.pipeline_id === c.pipeline_id && h.step_id === c.step_id,
        );
        return <QualityTrend history={checkHist} onFail={c.on_fail} />;
      },
    },
    {
      key: "pipeline",
      header: "Pipeline",
      width: 22,
      cell: (c) => (
        <button
          type="button"
          onClick={() => go({ screen: "pipeline", ws, id: c.pipeline_id })}
          className="inline-flex cursor-pointer items-center gap-1 truncate text-xs text-foreground hover:underline"
          title={`Open pipeline ${c.pipeline_name}`}
        >
          <Workflow className="size-4 shrink-0 text-muted" />
          <span className="truncate">{c.pipeline_name}</span>
          <ExternalLink className="size-3 shrink-0 opacity-70" />
        </button>
      ),
    },
    {
      key: "when",
      header: "Last check",
      align: "right",
      width: 16,
      cell: (c) => (
        <span className="text-xs text-muted">
          {c.latest ? when(c.latest.at_ms) : "Not run yet"}
        </span>
      ),
    },
  ];

  const historyColumns: Column<api.QualityHistoryItem>[] = [
    {
      key: "status",
      header: "Status",
      width: 14,
      cell: (h) => {
        const matched = checks.find(
          (c) => c.pipeline_id === h.pipeline_id && c.step_id === h.step_id,
        );
        const onFail = matched?.on_fail ?? "fail";
        if (h.passed) {
          return (
            <Badge tone="success" className="inline-flex items-center gap-1">
              <CheckCircle2 className="size-3" /> Pass
            </Badge>
          );
        }
        if (onFail === "warn") {
          return (
            <Badge tone="warning" className="inline-flex items-center gap-1">
              <AlertTriangle className="size-3" /> Warn
            </Badge>
          );
        }
        return (
          <Badge tone="danger" className="inline-flex items-center gap-1">
            <XCircle className="size-3" /> Fail
          </Badge>
        );
      },
    },
    {
      key: "step",
      header: "Check",
      cell: (h) => <span className="font-mono text-xs">{h.step_id}</span>,
    },
    {
      key: "pipeline",
      header: "Pipeline",
      cell: (h) => (
        <button
          type="button"
          onClick={() => go({ screen: "pipeline", ws, id: h.pipeline_id })}
          className="inline-flex cursor-pointer items-center gap-1 text-xs text-foreground hover:underline"
        >
          <Workflow className="size-4 text-muted" />
          <span>{h.pipeline_name}</span>
        </button>
      ),
    },
    {
      key: "value",
      header: "Value",
      align: "right",
      cell: (h) => <span className="font-mono text-xs">{h.value}</span>,
    },
    {
      key: "when",
      header: "When",
      align: "right",
      cell: (h) => <span className="text-xs text-muted">{when(h.at_ms)}</span>,
    },
  ];

  return (
    <div className="space-y-6">
      {/* Header Stat Strip */}
      <div className="flex flex-wrap items-center gap-2 border-b border-border pb-3 text-xs">
        <span className="font-medium text-foreground">
          {checks.length} {checks.length === 1 ? "check" : "checks"} configured
        </span>
        <span className="text-muted">·</span>
        <span className="text-success font-medium">{passing} passing</span>
        {failing > 0 && (
          <>
            <span className="text-muted">·</span>
            <span className="text-danger font-medium">{failing} failing</span>
          </>
        )}
        {warning > 0 && (
          <>
            <span className="text-muted">·</span>
            <span className="text-warning font-medium">{warning} warnings</span>
          </>
        )}
        {pending > 0 && (
          <>
            <span className="text-muted">·</span>
            <span className="text-muted">{pending} pending</span>
          </>
        )}
      </div>

      {/* Checks Table */}
      <div className="space-y-3">
        <h3 className="text-sm font-semibold text-foreground">Quality Checks</h3>
        <DataTable
          columns={columns}
          rows={checks}
          rowKey={(c) => `${c.pipeline_id}/${c.step_id}`}
          count={`${checks.length} ${checks.length === 1 ? "check" : "checks"}`}
          empty="No quality checks found."
        />
      </div>

      {/* Expanded Check Inspection Panel */}
      {expandedCheck && (() => {
        const [pId, sId] = expandedCheck.split("/");
        const check = checks.find((c) => c.pipeline_id === pId && c.step_id === sId);
        if (!check) return null;
        const checkHist = history.filter(
          (h) => h.pipeline_id === check.pipeline_id && h.step_id === check.step_id,
        );

        return (
          <div className="rounded-xl border border-border bg-card p-4 shadow-sm">
            <div className="flex items-center justify-between border-b border-border pb-3">
              <div className="flex items-center gap-2">
                <TerminalSquare className="size-4 text-muted" />
                <h4 className="font-mono text-sm font-semibold text-foreground">
                  {check.step_id}
                </h4>
                <Badge tone="neutral" className="uppercase text-2xs">
                  {check.on_fail === "warn" ? "Warn on fail" : "Fail on error"}
                </Badge>
              </div>
              <Button
                variant="ghost"
                size="sm"
                onClick={() => setExpandedCheck(null)}
              >
                Close
              </Button>
            </div>

            <div className="mt-3 grid grid-cols-1 gap-4 text-xs md:grid-cols-2">
              <div className="space-y-2">
                <div>
                  <span className="font-semibold text-foreground">Pipeline:</span>{" "}
                  <button
                    type="button"
                    onClick={() => go({ screen: "pipeline", ws, id: check.pipeline_id })}
                    className="inline-flex cursor-pointer items-center gap-1 font-medium text-foreground hover:underline"
                  >
                    {check.pipeline_name}
                    <ExternalLink className="size-3" />
                  </button>
                </div>
                <div>
                  <span className="font-semibold text-foreground">Expectation:</span>{" "}
                  <span className="font-mono text-foreground">
                    {check.expect.column} {check.expect.op} {check.expect.value}
                  </span>
                </div>
                <div>
                  <span className="font-semibold text-foreground">Latest Value:</span>{" "}
                  <span className="font-mono text-foreground">
                    {check.latest?.value ?? "—"}
                  </span>{" "}
                  {check.latest && (
                    <span className="text-muted">({when(check.latest.at_ms)})</span>
                  )}
                </div>
              </div>

              <div>
                <span className="font-semibold text-foreground">SQL Evaluation Query:</span>
                <pre className="mt-1 max-h-36 overflow-auto rounded-lg bg-background p-2.5 font-mono text-2xs text-foreground">
                  {check.sql}
                </pre>
              </div>
            </div>

            {checkHist.length > 0 && (
              <div className="mt-4 border-t border-border pt-3">
                <h5 className="mb-2 text-2xs font-semibold uppercase tracking-wider text-muted">
                  Recent Runs for this Check
                </h5>
                <DataTable
                  columns={historyColumns}
                  rows={checkHist}
                  rowKey={(h) => `${h.run_key}-${h.at_ms}`}
                  count={`${checkHist.length} runs`}
                />
              </div>
            )}
          </div>
        );
      })()}

      {/* Recent Evaluations History Table */}
      {history.length > 0 && (
        <div className="space-y-3 pt-2">
          <h3 className="text-sm font-semibold text-foreground">Recent Check Runs</h3>
          <DataTable
            columns={historyColumns}
            rows={history}
            rowKey={(h) => `${h.pipeline_id}/${h.step_id}/${h.run_key}/${h.at_ms}`}
            count={`${history.length} check runs`}
            empty="No history recorded yet."
          />
        </div>
      )}
    </div>
  );
}

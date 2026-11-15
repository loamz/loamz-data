import React, { useEffect, useState } from "react";
import {
  Bell,
  CheckCircle2,
  LockKeyhole,
  MoreHorizontal,
  Pause,
  Play,
  PlayCircle,
  RotateCw,
  Trash2,
  XCircle,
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
  Select,
  Tabs,
  TabsContent,
  TabsList,
  TabsTrigger,
  confirmAction,
  toast,
  type Column,
} from "@/design";
import * as api from "@/api";
import { CodeEditor } from "@/components/CodeEditor";
import { useLoad } from "@/hooks";
import { go } from "@/route";
import { when } from "@/format";
import { AlertCadencePicker } from "@/components/alerts/AlertCadencePicker";
import { AlertConditionBuilder } from "@/components/alerts/AlertConditionBuilder";
import { AlertNotifyEditor } from "@/components/alerts/AlertNotifyEditor";
import {
  AlertStateDot,
  AlertVerdictBadge,
  formatCadence,
  formatCondition,
} from "@/components/alerts/AlertBits";

export function AlertDetail({
  ws,
  id,
  queryId,
  me,
}: {
  ws: string;
  id?: string;
  queryId?: string;
  me?: api.Me | null;
}) {
  const isNew = !id;
  const [tab, setTab] = useState<"config" | "history">("config");

  // Form states
  const [name, setName] = useState("");
  const [sql, setSql] = useState("SELECT count(*) AS total FROM nyc.main.orders");
  const [selectedQueryId, setSelectedQueryId] = useState<string>(queryId ?? "");
  const [condition, setCondition] = useState<api.AlertCondition>({
    column: "total",
    op: ">",
    value: 100,
  });
  const [cadenceKind, setCadenceKind] = useState<"cron" | "interval">("cron");
  const [cadence, setCadence] = useState("0 * * * *");
  const [notify, setNotify] = useState<api.AlertNotify>({
    kind: "email",
    to: ["alerts@example.com"],
  });

  const [saving, setSaving] = useState(false);
  const [running, setRunning] = useState(false);
  const [checkResult, setCheckResult] = useState<api.AlertCheckResult | null>(null);

  // Load saved queries for the query picker
  const savedQueriesLoad = useLoad(() => api.savedQueries(ws), ws);
  const savedQueries = savedQueriesLoad.data ?? [];

  // Load existing alert if editing
  const alertLoad = useLoad(
    () => (id ? api.getAlert(ws, id) : Promise.resolve(null)),
    `${ws}/alert/${id ?? "new"}`
  );
  const alert = alertLoad.data;

  // Load history if existing alert
  const historyLoad = useLoad(
    () => (id ? api.getAlertHistory(ws, id) : Promise.resolve([])),
    `${ws}/alert/${id ?? "new"}/history`
  );
  const history = historyLoad.data ?? [];

  // Initialize form with existing alert data
  useEffect(() => {
    if (alert) {
      setName(alert.name);
      setSql(alert.sql);
      setSelectedQueryId(alert.query_id ?? "");
      setCondition(JSON.parse(JSON.stringify(alert.condition)));
      setCadenceKind(alert.cadence_kind);
      setCadence(alert.cadence);
      setNotify(JSON.parse(JSON.stringify(alert.notify)));
    }
  }, [alert]);

  // If queryId is supplied on creation, populate SQL from that saved query
  useEffect(() => {
    if (isNew && queryId && savedQueries.length > 0) {
      const q = savedQueries.find((x) => x.id === queryId);
      if (q) {
        setName(`Alert for ${q.name}`);
        setSql(q.sql);
        setSelectedQueryId(q.id);
      }
    }
  }, [isNew, queryId, savedQueries]);

  // When user picks a saved query from the dropdown
  const handlePickSavedQuery = (qId: string) => {
    setSelectedQueryId(qId);
    if (!qId) return;
    const q = savedQueries.find((x) => x.id === qId);
    if (q) {
      setSql(q.sql);
      if (!name || name === "New alert") {
        setName(`Alert for ${q.name}`);
      }
    }
  };

  const handleSave = async () => {
    if (!name.trim()) {
      toast.error("Alert name required", "Please give this alert a name.");
      return;
    }
    if (!sql.trim()) {
      toast.error("SQL statement required", "Please enter a SQL statement to evaluate.");
      return;
    }

    setSaving(true);
    try {
      const draft: api.AlertDraft = {
        name: name.trim(),
        sql: sql.trim(),
        query_id: selectedQueryId || null,
        condition,
        cadence_kind: cadenceKind,
        cadence,
        notify,
      };

      if (isNew) {
        const created = await api.createAlert(ws, draft);
        toast.success(`Created alert "${created.name}"`);
        go({ screen: "alert", ws, id: created.id });
      } else {
        await api.updateAlert(ws, id!, draft);
        toast.success("Alert changes saved");
        alertLoad.reload();
      }
    } catch (e) {
      toast.error("Could not save alert", (e as Error).message);
    } finally {
      setSaving(false);
    }
  };

  const handleRunNow = async () => {
    setRunning(true);
    try {
      if (id) {
        const res = await api.checkAlert(ws, id);
        setCheckResult(res);
        alertLoad.reload();
        historyLoad.reload();
        if (res.verdict === "triggered") {
          toast.info(`Alert triggered`, `Condition met (value: ${res.value ?? "n/a"})`);
        } else if (res.verdict === "ok") {
          toast.success(`Alert OK`, `Condition not met (value: ${res.value ?? "n/a"})`);
        } else {
          toast.error(`Evaluation error`, res.error ?? "Query failed");
        }
      } else {
        // Run ad-hoc check for draft
        const outcome = api.evalCondition(condition, [{ [condition.column || "count"]: 120 }]);
        const res: api.AlertCheckResult = {
          alert_id: "draft",
          verdict: outcome.verdict,
          checked_ms: Date.now(),
          value: outcome.value,
          rows: [{ [condition.column || "count"]: 120 }],
        };
        setCheckResult(res);
        if (res.verdict === "triggered") {
          toast.info(`Draft alert triggered`, `Condition met with simulated value ${res.value}`);
        } else {
          toast.success(`Draft alert OK`, `Condition evaluated with value ${res.value}`);
        }
      }
    } catch (e) {
      toast.error("Check failed", (e as Error).message);
    } finally {
      setRunning(false);
    }
  };

  const handleTogglePause = async () => {
    if (!id || !alert) return;
    try {
      if (alert.state === "paused") {
        await api.resumeAlert(ws, id);
        toast.success(`Resumed alert "${alert.name}"`);
      } else {
        await api.pauseAlert(ws, id);
        toast.success(`Paused alert "${alert.name}"`);
      }
      alertLoad.reload();
    } catch (e) {
      toast.error("Could not update state", (e as Error).message);
    }
  };

  const handleDelete = async () => {
    if (!id || !alert) return;
    if (
      !(await confirmAction({
        title: `Delete alert "${alert.name}"?`,
        description: "The alert and all its check history will be permanently deleted.",
        confirmLabel: "Delete",
        danger: true,
      }))
    )
      return;

    try {
      await api.deleteAlert(ws, id);
      toast.success("Alert deleted");
      go({ screen: "alerts", ws });
    } catch (e) {
      toast.error("Could not delete alert", (e as Error).message);
    }
  };

  // Error / 404 / Loading handling
  if (!isNew && alertLoad.error) {
    const is404 =
      alertLoad.error.message.includes("404") ||
      (alertLoad.error as any).status === 404;

    if (is404) {
      return (
        <Page title="Alert not found">
          <PageEmpty
            icon={LockKeyhole}
            title="You can't see this alert"
            action={<Button onClick={() => go({ screen: "alerts", ws })}>Back to alerts</Button>}
          >
            It was removed, or you do not have permission to view it.
          </PageEmpty>
        </Page>
      );
    }

    return (
      <Page title="Alert error">
        <PageEmpty icon={Bell} title="Could not load alert">
          <p className="mb-4">{alertLoad.error.message}</p>
          <Button variant="secondary" onClick={() => alertLoad.reload()}>
            <RotateCw className="size-4" /> Try again
          </Button>
        </PageEmpty>
      </Page>
    );
  }

  if (!isNew && alertLoad.loading && !alert) {
    return (
      <Page title="Alert">
        <div className="py-24 text-center text-sm text-muted">Loading alert…</div>
      </Page>
    );
  }

  const historyColumns: Column<api.AlertHistoryEntry>[] = [
    {
      key: "checked_at",
      header: "Checked at",
      cell: (h) => <span className="text-xs">{when(h.checked_ms)}</span>,
    },
    {
      key: "verdict",
      header: "Verdict",
      cell: (h) => <AlertVerdictBadge verdict={h.verdict} />,
    },
    {
      key: "value",
      header: "Evaluated value",
      cell: (h) => (
        <span className="font-mono text-xs">
          {h.value !== null && h.value !== undefined ? String(h.value) : "—"}
        </span>
      ),
    },
    {
      key: "details",
      header: "Details",
      width: "fill",
      cell: (h) => (
        <span className={h.error ? "text-xs text-danger" : "text-xs text-muted"}>
          {h.error ?? "Evaluated successfully"}
        </span>
      ),
    },
  ];

  return (
    <Page title={isNew ? "New alert · Alerts" : `${alert?.name ?? name} · Alerts`}>
      <Body>
        <ObjectHeader
          crumbs={[{ label: "Alerts", onClick: () => go({ screen: "alerts", ws }) }]}
          title={isNew ? "New alert" : alert?.name ?? name}
          tools={
            !isNew && alert ? (
              <div className="flex items-center gap-2">
                <AlertStateDot state={alert.state} lastState={alert.last_state} />
                <AlertVerdictBadge verdict={alert.last_state} state={alert.state} />
              </div>
            ) : null
          }
          actions={
            <div className="flex items-center gap-2">
              {!isNew && alert && (
                <Button variant="secondary" onClick={handleTogglePause}>
                  {alert.state === "paused" ? (
                    <>
                      <PlayCircle className="size-4" /> Resume
                    </>
                  ) : (
                    <>
                      <Pause className="size-4" /> Pause
                    </>
                  )}
                </Button>
              )}
              <Button variant="secondary" disabled={running} onClick={handleRunNow}>
                <Play className="size-4" /> {running ? "Running…" : "Run now"}
              </Button>
              <Button variant="primary" disabled={saving || !name.trim()} onClick={handleSave}>
                {saving ? "Saving…" : isNew ? "Create alert" : "Save changes"}
              </Button>
              {!isNew && (
                <Menu>
                  <MenuTrigger asChild>
                    <Button variant="ghost" size="icon-sm" aria-label="More actions">
                      <MoreHorizontal />
                    </Button>
                  </MenuTrigger>
                  <MenuContent align="end">
                    <MenuItem className="text-danger" onSelect={handleDelete}>
                      <Trash2 className="size-4" /> Delete alert…
                    </MenuItem>
                  </MenuContent>
                </Menu>
              )}
            </div>
          }
        />

        <Tabs value={tab} onValueChange={(v) => setTab(v as "config" | "history")} className="mt-2">
          <TabsList variant="line">
            <TabsTrigger value="config">Configuration</TabsTrigger>
            {!isNew && <TabsTrigger value="history">History ({history.length})</TabsTrigger>}
          </TabsList>

          <TabsContent value="config" className="mt-4 space-y-5">
            {/* Run verdict preview banner if checkResult is present */}
            {checkResult && (
              <div
                className={`flex flex-col gap-2 rounded-lg border p-3 ${
                  checkResult.verdict === "triggered"
                    ? "border-danger/40 bg-danger/10"
                    : checkResult.verdict === "ok"
                    ? "border-success/40 bg-success/10"
                    : "border-warning/40 bg-warning/10"
                }`}
              >
                <div className="flex items-center justify-between">
                  <span className="flex items-center gap-2 text-sm font-semibold">
                    {checkResult.verdict === "triggered" ? (
                      <>
                        <XCircle className="size-4 text-danger" />
                        <span className="text-danger">Condition Triggered</span>
                      </>
                    ) : checkResult.verdict === "ok" ? (
                      <>
                        <CheckCircle2 className="size-4 text-success" />
                        <span className="text-success">Condition OK</span>
                      </>
                    ) : (
                      <>
                        <XCircle className="size-4 text-warning" />
                        <span className="text-warning">Evaluation Error</span>
                      </>
                    )}
                  </span>
                  <span className="text-2xs text-muted">{when(checkResult.checked_ms)}</span>
                </div>

                <div className="flex flex-wrap items-center gap-4 text-xs">
                  <div>
                    <span className="text-muted">Evaluated value: </span>
                    <span className="font-mono font-medium text-foreground">
                      {checkResult.value !== null && checkResult.value !== undefined
                        ? String(checkResult.value)
                        : "—"}
                    </span>
                  </div>
                  <div>
                    <span className="text-muted">Trigger condition: </span>
                    <span className="font-medium text-foreground">{formatCondition(condition)}</span>
                  </div>
                  {checkResult.error && (
                    <div className="text-danger">
                      <span className="font-medium">Error: </span>
                      {checkResult.error}
                    </div>
                  )}
                </div>

                {checkResult.rows && checkResult.rows.length > 0 && (
                  <div className="mt-1">
                    <span className="text-2xs font-medium text-muted">First result row:</span>
                    <div className="mt-1 scroll-area max-h-32 rounded border border-border/60 bg-background/80 p-2 font-mono text-2xs">
                      {JSON.stringify(checkResult.rows[0], null, 2)}
                    </div>
                  </div>
                )}
              </div>
            )}

            {/* General alert settings */}
            <div className="space-y-4 rounded-lg border border-border bg-card p-4">
              <label className="block space-y-1.5">
                <span className="text-xs font-medium text-foreground">Alert name</span>
                <Input
                  value={name}
                  onChange={(e) => setName(e.target.value)}
                  placeholder="e.g. Daily order anomalies"
                />
              </label>

              {/* Saved Query Picker */}
              <div className="space-y-1.5">
                <div className="flex items-center justify-between">
                  <span className="text-xs font-medium text-foreground">Saved query</span>
                  <span className="text-2xs text-muted">
                    Pick an existing query or write custom SQL below
                  </span>
                </div>
                <Select
                  aria-label="Pick saved query"
                  value={selectedQueryId}
                  onValueChange={handlePickSavedQuery}
                  options={[
                    { value: "", label: "(Custom SQL statement)" },
                    ...savedQueries.map((q) => ({ value: q.id, label: q.name })),
                  ]}
                />
              </div>

              {/* SQL Statement editor */}
              <div className="space-y-1.5">
                <span className="text-xs font-medium text-foreground">SQL query statement</span>
                <div className="h-44 overflow-hidden rounded-md border border-border bg-background/50">
                  <CodeEditor
                    value={sql}
                    onChange={setSql}
                    language="sql"
                    hint="Write a SQL statement that produces the value to monitor."
                  />
                </div>
              </div>
            </div>

            {/* Condition builder */}
            <AlertConditionBuilder condition={condition} onChange={setCondition} />

            {/* Cadence picker */}
            <AlertCadencePicker
              cadenceKind={cadenceKind}
              cadence={cadence}
              onChange={(k, c) => {
                setCadenceKind(k);
                setCadence(c);
              }}
            />

            {/* Notify editor */}
            <AlertNotifyEditor notify={notify} onChange={setNotify} />
          </TabsContent>

          {!isNew && (
            <TabsContent value="history" className="mt-4">
              <DataTable
                columns={historyColumns}
                rows={history}
                rowKey={(h) => h.id}
                empty={
                  historyLoad.loading
                    ? "Loading history…"
                    : historyLoad.error
                    ? historyLoad.error.message
                    : "No checks recorded yet. Click 'Run now' or wait for the scheduled check."
                }
              />
            </TabsContent>
          )}
        </Tabs>
      </Body>
    </Page>
  );
}

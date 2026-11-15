export type AlertOperator = ">" | ">=" | "<" | "<=" | "==" | "!=" | "rows_exist" | "no_rows";
export type AlertState = "active" | "paused";
export type AlertVerdict = "ok" | "triggered" | "error";

export interface AlertCondition {
  column?: string;
  op: AlertOperator;
  value?: number | string;
}

export type AlertNotify =
  | { kind: "webhook"; ref: string; to?: never }
  | { kind: "email"; to: string[]; ref?: never }
  | { kind: "both"; ref: string; to: string[] };

export interface Alert {
  id: string;
  workspace_id: string;
  name: string;
  owner: string;
  sql: string;
  query_id?: string | null;
  condition: AlertCondition;
  cadence_kind: "cron" | "interval";
  cadence: string;
  notify: AlertNotify;
  state: AlertState;
  last_checked_ms: number | null;
  last_state: AlertVerdict | null;
  last_value: string | number | null;
  shared?: boolean;
  created_ms: number;
  updated_ms: number;
}

export interface AlertDraft {
  name: string;
  sql: string;
  query_id?: string | null;
  condition: AlertCondition;
  cadence_kind: "cron" | "interval";
  cadence: string;
  notify: AlertNotify;
  shared?: boolean;
}

export interface AlertHistoryEntry {
  id: string;
  alert_id: string;
  checked_ms: number;
  verdict: AlertVerdict;
  value: string | number | null;
  error?: string | null;
}

export interface AlertCheckResult {
  alert_id: string;
  verdict: AlertVerdict;
  checked_ms: number;
  value: string | number | null;
  error?: string | null;
  rows?: Record<string, unknown>[];
}

export function isMockEnabled(): boolean {
  if (typeof window === "undefined") return false;
  try {
    return new URLSearchParams(window.location.search).get("mock") === "1";
  } catch {
    return false;
  }
}

export function evaluateCondition(
  condition: AlertCondition,
  rows: Record<string, unknown>[]
): { verdict: "ok" | "triggered"; value: string | number | null } {
  if (condition.op === "rows_exist") {
    const triggered = rows.length > 0;
    return { verdict: triggered ? "triggered" : "ok", value: rows.length };
  }
  if (condition.op === "no_rows") {
    const triggered = rows.length === 0;
    return { verdict: triggered ? "triggered" : "ok", value: rows.length };
  }

  if (rows.length === 0) {
    return { verdict: "ok", value: null };
  }

  const firstRow = rows[0]!;
  let rawVal: unknown;
  if (condition.column && condition.column in firstRow) {
    rawVal = firstRow[condition.column];
  } else {
    // take the first value of the row
    const values = Object.values(firstRow);
    rawVal = values.length > 0 ? values[0] : null;
  }

  const numRow = Number(rawVal);
  const numTarget = Number(condition.value);
  const isNumeric = !isNaN(numRow) && !isNaN(numTarget) && condition.value !== "" && condition.value !== undefined;

  let triggered = false;
  switch (condition.op) {
    case ">":
      triggered = isNumeric ? numRow > numTarget : String(rawVal) > String(condition.value ?? "");
      break;
    case ">=":
      triggered = isNumeric ? numRow >= numTarget : String(rawVal) >= String(condition.value ?? "");
      break;
    case "<":
      triggered = isNumeric ? numRow < numTarget : String(rawVal) < String(condition.value ?? "");
      break;
    case "<=":
      triggered = isNumeric ? numRow <= numTarget : String(rawVal) <= String(condition.value ?? "");
      break;
    case "==":
      triggered = isNumeric ? numRow === numTarget : String(rawVal) === String(condition.value ?? "");
      break;
    case "!=":
      triggered = isNumeric ? numRow !== numTarget : String(rawVal) !== String(condition.value ?? "");
      break;
  }

  return {
    verdict: triggered ? "triggered" : "ok",
    value: rawVal as string | number | null,
  };
}

export function formatNotifySummary(notify: AlertNotify | null | undefined): string {
  if (!notify) return "No notifications";
  if (notify.kind === "webhook") {
    return `Webhook: ${notify.ref}`;
  }
  if (notify.kind === "email") {
    return `Email: ${notify.to.join(", ")}`;
  }
  if (notify.kind === "both") {
    return `Webhook: ${notify.ref} · Email: ${notify.to.join(", ")}`;
  }
  return "None";
}

const NOW = Date.now();
const MINUTE = 60 * 1000;
const HOUR = 60 * MINUTE;

const SEED_ALERTS: Alert[] = [
  {
    id: "alt-order-spike-01",
    workspace_id: "default",
    name: "High order volume",
    owner: "ana",
    sql: "SELECT count(*) AS order_count FROM nyc.main.orders WHERE created_at >= NOW() - INTERVAL 1 HOUR",
    query_id: null,
    condition: { column: "order_count", op: ">", value: 500 },
    cadence_kind: "cron",
    cadence: "*/15 * * * *",
    notify: { kind: "webhook", ref: "loamz-data/hooks#ops-team" },
    state: "active",
    last_checked_ms: NOW - 10 * MINUTE,
    last_state: "triggered",
    last_value: 642,
    shared: true,
    created_ms: NOW - 7 * 24 * HOUR,
    updated_ms: NOW - 2 * HOUR,
  },
  {
    id: "alt-err-rate-02",
    workspace_id: "default",
    name: "Ingest errors detected",
    owner: "ana",
    sql: "SELECT count(*) AS bad_rows FROM nyc.iot.staged_readings WHERE status = 'error'",
    query_id: null,
    condition: { op: "rows_exist" },
    cadence_kind: "cron",
    cadence: "0 * * * *",
    notify: { kind: "email", to: ["data-alerts@example.com", "ana@example.com"] },
    state: "active",
    last_checked_ms: NOW - 35 * MINUTE,
    last_state: "ok",
    last_value: 0,
    shared: true,
    created_ms: NOW - 14 * 24 * HOUR,
    updated_ms: NOW - 24 * HOUR,
  },
  {
    id: "alt-freshness-03",
    workspace_id: "default",
    name: "Trip telemetry stale",
    owner: "usr_ops_lead",
    sql: "SELECT count(*) AS recent_trips FROM nyc.main.trips WHERE dropoff_datetime >= NOW() - INTERVAL 2 HOUR",
    query_id: null,
    condition: { column: "recent_trips", op: "==", value: 0 },
    cadence_kind: "interval",
    cadence: "3600",
    notify: { kind: "both", ref: "loamz-data/hooks#pagerduty", to: ["oncall@example.com"] },
    state: "paused",
    last_checked_ms: NOW - 2 * HOUR,
    last_state: "ok",
    last_value: 120,
    shared: false,
    created_ms: NOW - 30 * 24 * HOUR,
    updated_ms: NOW - 5 * 24 * HOUR,
  },
  {
    id: "alt-null-check-04",
    workspace_id: "default",
    name: "Missing customer IDs in payments",
    owner: "ana",
    sql: "SELECT count(*) AS null_customers FROM nyc.main.payments WHERE customer_id IS NULL",
    query_id: null,
    condition: { column: "null_customers", op: ">", value: 0 },
    cadence_kind: "cron",
    cadence: "0 0 * * *",
    notify: { kind: "email", to: ["compliance@example.com"] },
    state: "active",
    last_checked_ms: NOW - 50 * MINUTE,
    last_state: "error",
    last_value: null,
    shared: true,
    created_ms: NOW - 3 * 24 * HOUR,
    updated_ms: NOW - 50 * MINUTE,
  },
];

function makeSeedHistory(alertId: string): AlertHistoryEntry[] {
  if (alertId === "alt-order-spike-01") {
    return [
      { id: "h-01-1", alert_id: alertId, checked_ms: NOW - 10 * MINUTE, verdict: "triggered", value: 642 },
      { id: "h-01-2", alert_id: alertId, checked_ms: NOW - 25 * MINUTE, verdict: "triggered", value: 521 },
      { id: "h-01-3", alert_id: alertId, checked_ms: NOW - 40 * MINUTE, verdict: "ok", value: 489 },
      { id: "h-01-4", alert_id: alertId, checked_ms: NOW - 55 * MINUTE, verdict: "ok", value: 312 },
      { id: "h-01-5", alert_id: alertId, checked_ms: NOW - 70 * MINUTE, verdict: "ok", value: 298 },
    ];
  }
  if (alertId === "alt-err-rate-02") {
    return [
      { id: "h-02-1", alert_id: alertId, checked_ms: NOW - 35 * MINUTE, verdict: "ok", value: 0 },
      { id: "h-02-2", alert_id: alertId, checked_ms: NOW - 95 * MINUTE, verdict: "ok", value: 0 },
      { id: "h-02-3", alert_id: alertId, checked_ms: NOW - 155 * MINUTE, verdict: "triggered", value: 3 },
    ];
  }
  if (alertId === "alt-null-check-04") {
    return [
      { id: "h-04-1", alert_id: alertId, checked_ms: NOW - 50 * MINUTE, verdict: "error", value: null, error: "Relation 'nyc.main.payments' not found on warehouse" },
      { id: "h-04-2", alert_id: alertId, checked_ms: NOW - 24 * HOUR, verdict: "ok", value: 0 },
    ];
  }
  return [
    { id: `h-${alertId}-1`, alert_id: alertId, checked_ms: NOW - 2 * HOUR, verdict: "ok", value: 120 },
  ];
}

class AlertMockStore {
  private alerts: Map<string, Alert> = new Map();
  private historyMap: Map<string, AlertHistoryEntry[]> = new Map();

  constructor() {
    this.reset();
  }

  reset() {
    this.alerts.clear();
    this.historyMap.clear();
    for (const a of SEED_ALERTS) {
      this.alerts.set(a.id, { ...a, condition: { ...a.condition }, notify: { ...a.notify } });
      this.historyMap.set(a.id, makeSeedHistory(a.id));
    }
  }

  list(ws: string, query?: string): Alert[] {
    const list = Array.from(this.alerts.values()).filter((a) => !ws || a.workspace_id === ws || a.workspace_id === "default");
    const q = (query ?? "").toLowerCase().trim();
    if (!q) return list;
    return list.filter(
      (a) =>
        a.id.toLowerCase().includes(q) ||
        a.name.toLowerCase().includes(q) ||
        a.owner.toLowerCase().includes(q) ||
        a.sql.toLowerCase().includes(q)
    );
  }

  get(ws: string, id: string): Alert | null {
    const a = this.alerts.get(id);
    if (!a) return null;
    return JSON.parse(JSON.stringify(a));
  }

  create(ws: string, draft: AlertDraft, owner = "ana"): Alert {
    const id = `alt-${draft.name.toLowerCase().replace(/[^a-z0-9]+/g, "-")}-${Date.now().toString(36).slice(-4)}`;
    const now = Date.now();
    const alert: Alert = {
      id,
      workspace_id: ws,
      name: draft.name,
      owner,
      sql: draft.sql,
      query_id: draft.query_id ?? null,
      condition: JSON.parse(JSON.stringify(draft.condition)),
      cadence_kind: draft.cadence_kind,
      cadence: draft.cadence,
      notify: JSON.parse(JSON.stringify(draft.notify)),
      state: "active",
      last_checked_ms: null,
      last_state: null,
      last_value: null,
      shared: draft.shared ?? true,
      created_ms: now,
      updated_ms: now,
    };
    this.alerts.set(id, alert);
    this.historyMap.set(id, []);
    return alert;
  }

  update(ws: string, id: string, draft: Partial<AlertDraft>): Alert {
    const a = this.alerts.get(id);
    if (!a) throw new Error("Alert not found");
    const now = Date.now();
    const updated: Alert = {
      ...a,
      name: draft.name ?? a.name,
      sql: draft.sql ?? a.sql,
      query_id: draft.query_id !== undefined ? draft.query_id : a.query_id,
      condition: draft.condition ? JSON.parse(JSON.stringify(draft.condition)) : a.condition,
      cadence_kind: draft.cadence_kind ?? a.cadence_kind,
      cadence: draft.cadence ?? a.cadence,
      notify: draft.notify ? JSON.parse(JSON.stringify(draft.notify)) : a.notify,
      shared: draft.shared !== undefined ? draft.shared : a.shared,
      updated_ms: now,
    };
    this.alerts.set(id, updated);
    return updated;
  }

  delete(ws: string, id: string): void {
    this.alerts.delete(id);
    this.historyMap.delete(id);
  }

  pause(ws: string, id: string): Alert {
    const a = this.alerts.get(id);
    if (!a) throw new Error("Alert not found");
    a.state = "paused";
    a.updated_ms = Date.now();
    return a;
  }

  resume(ws: string, id: string): Alert {
    const a = this.alerts.get(id);
    if (!a) throw new Error("Alert not found");
    a.state = "active";
    a.updated_ms = Date.now();
    return a;
  }

  check(ws: string, id: string, sampleRows?: Record<string, unknown>[]): AlertCheckResult {
    const a = this.alerts.get(id);
    if (!a) throw new Error("Alert not found");

    const now = Date.now();
    let rows: Record<string, unknown>[] = sampleRows ?? [];

    if (!sampleRows) {
      // Simulate rows based on SQL or alert condition for demo/mock purposes
      if (a.sql.toLowerCase().includes("count(*)")) {
        const val = a.name.includes("High") ? 550 : 0;
        const col = a.condition.column || "count";
        rows = [{ [col]: val }];
      } else {
        rows = [{ result: 100 }];
      }
    }

    const outcome = evaluateCondition(a.condition, rows);
    a.last_checked_ms = now;
    a.last_state = outcome.verdict;
    a.last_value = outcome.value;

    const histEntry: AlertHistoryEntry = {
      id: `h-${id}-${now.toString(36)}`,
      alert_id: id,
      checked_ms: now,
      verdict: outcome.verdict,
      value: outcome.value,
    };
    const hist = this.historyMap.get(id) ?? [];
    this.historyMap.set(id, [histEntry, ...hist]);

    return {
      alert_id: id,
      verdict: outcome.verdict,
      checked_ms: now,
      value: outcome.value,
      rows,
    };
  }

  history(ws: string, id: string): AlertHistoryEntry[] {
    const hist = this.historyMap.get(id) ?? [];
    return JSON.parse(JSON.stringify(hist));
  }
}

export const alertMockStore = new AlertMockStore();

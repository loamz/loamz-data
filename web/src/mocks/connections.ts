import type { Connection, ConnectionTestResult, CreateConnectionRequest, IngestRequest, Kernel, CreateKernelRequest, Run } from "@/api";

// Active when URL has ?mock=1 or fallback on 404 / 501
export function isMockActive(): boolean {
  if (typeof window === "undefined") return false;
  try {
    return new URLSearchParams(window.location.search).get("mock") === "1";
  } catch {
    return false;
  }
}

export function shouldFallback(err: unknown): boolean {
  if (isMockActive()) return true;
  if (!err) return false;
  const status = (err as { status?: number }).status;
  if (status === 404 || status === 501 || status === 0) return true;
  const msg = (err as Error).message || "";
  return /not found|404|501|not implemented|failed to fetch|cannot connect|network/i.test(msg);
}

const DEFAULT_CONNECTIONS: Connection[] = [
  {
    name: "prod_pg",
    kind: "postgres",
    host: "db-prod.internal.loamz.net",
    port: 5432,
    database: "production",
    username: "loamz_read",
    secret: "loamz-data/conn#prod_pg",
    allowed_hosts: ["db-prod.internal.loamz.net"],
    last_tested_ms: Date.now() - 120_000,
    status: "ok",
    used_by: ["daily_orders_pipeline", "user_sync_job"],
    created_ms: Date.now() - 86400000 * 5,
  },
  {
    name: "analytics_mysql",
    kind: "mysql",
    host: "mysql.warehouse.internal",
    port: 3306,
    database: "analytics",
    username: "ro_analytics",
    secret: "loamz-data/conn#analytics_mysql",
    allowed_hosts: ["mysql.warehouse.internal"],
    last_tested_ms: Date.now() - 3600_000 * 4,
    status: "ok",
    used_by: ["marketing_attribution"],
    created_ms: Date.now() - 86400000 * 12,
  },
  {
    name: "stripe_api",
    kind: "http",
    host: "https://api.stripe.com/v1",
    allowed_hosts: ["api.stripe.com"],
    secret: "loamz-data/conn#stripe_api",
    last_tested_ms: Date.now() - 86400000,
    status: "ok",
    used_by: ["stripe_billing_ingest"],
    created_ms: Date.now() - 86400000 * 30,
  },
  {
    name: "data_lake_s3",
    kind: "s3",
    host: "s3.us-east-1.amazonaws.com",
    database: "external-landing-bucket",
    allowed_hosts: ["s3.us-east-1.amazonaws.com"],
    secret: "loamz-data/conn#data_lake_s3",
    last_tested_ms: null,
    status: "untested",
    used_by: [],
    created_ms: Date.now() - 86400000 * 2,
  },
  {
    name: "growth_sheets",
    kind: "sheets",
    host: "docs.google.com/spreadsheets/d/1BxiMVs0XRA5nFMdKvBdBZjgmUUqptlbs74OgvE2upms",
    allowed_hosts: ["sheets.googleapis.com"],
    secret: "loamz-data/conn#growth_sheets",
    last_tested_ms: Date.now() - 300_000,
    status: "ok",
    used_by: [],
    created_ms: Date.now() - 86400000,
  },
];

const DEFAULT_KERNELS: Kernel[] = [
  {
    id: "k-default-py3",
    name: "Python 3 (default)",
    state: "idle",
    compute: "machine-1",
    created_ms: Date.now() - 1800_000,
    last_active_ms: Date.now() - 240_000,
    idle_seconds: 240,
  },
];

const memoryConnections = new Map<string, Connection[]>();
const memoryKernels = new Map<string, Kernel[]>();

function getWsConnections(ws: string): Connection[] {
  let list = memoryConnections.get(ws);
  if (!list) {
    list = [...DEFAULT_CONNECTIONS];
    memoryConnections.set(ws, list);
  }
  return list;
}

function getWsKernels(ws: string): Kernel[] {
  let list = memoryKernels.get(ws);
  if (!list) {
    list = [...DEFAULT_KERNELS];
    memoryKernels.set(ws, list);
  }
  return list;
}

export async function getConnections(ws: string): Promise<Connection[]> {
  return [...getWsConnections(ws)];
}

export async function createConnection(ws: string, req: CreateConnectionRequest): Promise<Connection> {
  const list = getWsConnections(ws);
  const existing = list.find((c) => c.name.toLowerCase() === req.name.toLowerCase().trim());
  if (existing) {
    throw new Error(`A connection named '${req.name}' already exists.`);
  }

  const conn: Connection = {
    name: req.name.trim(),
    kind: req.kind,
    host: req.host.trim(),
    port: req.port,
    database: req.database?.trim(),
    username: req.username?.trim(),
    secret: `loamz-data/conn#${req.name.trim()}`,
    allowed_hosts: req.allowed_hosts && req.allowed_hosts.length > 0 ? req.allowed_hosts : [req.host.trim()],
    last_tested_ms: Date.now(),
    status: "ok",
    used_by: [],
    created_ms: Date.now(),
  };

  list.unshift(conn);
  return conn;
}

export async function deleteConnection(ws: string, name: string): Promise<void> {
  const list = getWsConnections(ws);
  const idx = list.findIndex((c) => c.name.toLowerCase() === name.toLowerCase());
  if (idx >= 0) {
    list.splice(idx, 1);
  }
}

export async function testConnection(
  ws: string,
  name: string,
  options?: { table?: string; query?: string }
): Promise<ConnectionTestResult> {
  const list = getWsConnections(ws);
  const conn = list.find((c) => c.name.toLowerCase() === name.toLowerCase());
  if (!conn) {
    return {
      ok: false,
      message: `Connection '${name}' not found.`,
      latency_ms: 15,
    };
  }

  conn.last_tested_ms = Date.now();
  conn.status = "ok";

  const sampleTables =
    conn.kind === "postgres"
      ? ["orders", "customers", "line_items", "products", "audit_log"]
      : conn.kind === "mysql"
        ? ["users", "sessions", "pageviews", "events"]
        : conn.kind === "http"
          ? ["charges", "invoices", "refunds", "disputes"]
          : conn.kind === "s3"
            ? ["events_parquet", "raw_logs", "device_telemetry"]
            : ["sheet1", "q4_targets", "team_roster"];

  const targetTable = options?.table || sampleTables[0];
  const columns =
    options?.query
      ? ["id", "query_col_1", "query_col_2", "timestamp", "status"]
      : ["id", "entity_key", "name", "amount", "status", "created_at"];

  // Generate 20 preview rows
  const rows: (string | number | boolean | null)[][] = Array.from({ length: 20 }, (_, i) => [
    `row-${i + 1}`,
    `CUST-${1000 + i}`,
    `Record ${i + 1} (${targetTable})`,
    Math.round((i * 123.45 + 50) * 100) / 100,
    i % 5 === 0 ? "pending" : "completed",
    new Date(Date.now() - i * 3600_000).toISOString(),
  ]);

  return {
    ok: true,
    message: `Connected successfully to ${conn.host} (latency: 38ms)`,
    latency_ms: 38,
    tables: sampleTables,
    columns,
    rows,
  };
}

export async function submitIngest(ws: string, req: IngestRequest): Promise<Run> {
  const id = `run-ingest-${Date.now().toString(36)}`;
  const tableName = req.source.tables?.[0] || req.source.endpoint || (req.source.query ? "custom_query" : "source");
  return {
    id,
    kind: "job",
    state: "succeeded",
    title: `Ingest ${req.connection}.${tableName} → ${req.target}`,
    requested_by: "user:you",
    on_behalf_of: "",
    target_id: "compute-default",
    created_ms: Date.now(),
    started_ms: Date.now(),
    finished_ms: Date.now() + 1840,
    error: "",
    exit_code: 0,
    cancelling: false,
    queued_ms: 120,
    run_ms: 1840,
    stdout: JSON.stringify({
      rows: 1420,
      target: req.target,
      mode: req.mode,
      key: req.key,
      connection: req.connection,
    }),
  };
}

export async function getKernels(ws: string): Promise<Kernel[]> {
  const list = getWsKernels(ws);
  const now = Date.now();
  return list.map((k) => ({
    ...k,
    idle_seconds: Math.max(0, Math.floor((now - (k.last_active_ms ?? k.last_activity_ms ?? now)) / 1000)),
  }));
}

export async function startKernel(ws: string, req: CreateKernelRequest = {}): Promise<Kernel> {
  const list = getWsKernels(ws);
  const id = `k-${Date.now().toString(36)}`;
  const kernel: Kernel = {
    id,
    name: req.name || `Python 3 (${req.compute || "serverless"})`,
    state: "idle",
    compute: req.compute || "serverless",
    created_ms: Date.now(),
    last_active_ms: Date.now(),
    idle_seconds: 0,
  };
  list.unshift(kernel);
  return kernel;
}

export async function deleteKernel(ws: string, id: string): Promise<void> {
  const list = getWsKernels(ws);
  const idx = list.findIndex((k) => k.id === id);
  if (idx >= 0) {
    list.splice(idx, 1);
  }
}

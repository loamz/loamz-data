import {
  AlertTriangle,
  Cable,
  CheckCircle2,
  ChevronRight,
  Database,
  ExternalLink,
  Eye,
  FileCode,
  Globe,
  Loader2,
  Play,
  RefreshCw,
  Table2,
  XCircle,
} from "lucide-react";
import { useEffect, useState } from "react";
import * as api from "@/api";
import {
  Badge,
  Button,
  DataTable,
  Input,
  PageEmpty,
  Select,
  toast,
  type Column,
} from "@/design";
import { parseTargetTable } from "@/ingestUtils";
import { go } from "@/route";

export interface DatabaseIngestProps {
  ws: string;
  onSuccess?: (run: api.Run) => void;
  onCancel?: () => void;
}

type SourceKind = "table" | "query" | "endpoint";

export function DatabaseIngest({ ws, onSuccess, onCancel }: DatabaseIngestProps) {
  // Connections loading
  const [connections, setConnections] = useState<api.Connection[]>([]);
  const [loadingConns, setLoadingConns] = useState(true);
  const [connsError, setConnsError] = useState<string | null>(null);

  // Form selections
  const [selectedConn, setSelectedConn] = useState<string>("");
  const [sourceKind, setSourceKind] = useState<SourceKind>("table");
  const [tableName, setTableName] = useState("orders");
  const [customQuery, setCustomQuery] = useState("SELECT * FROM orders LIMIT 1000");
  const [endpoint, setEndpoint] = useState("/charges");
  const [targetTable, setTargetTable] = useState("main.default.orders");
  const [mode, setMode] = useState<"replace" | "append" | "merge">("replace");
  const [mergeKey, setMergeKey] = useState("id");

  // Available sample tables from test route
  const [availableTables, setAvailableTables] = useState<string[]>([]);

  // Preview state
  const [previewLoading, setPreviewLoading] = useState(false);
  const [previewError, setPreviewError] = useState<string | null>(null);
  const [previewData, setPreviewData] = useState<{
    columns: string[];
    rows: (string | number | boolean | null)[][];
    latency_ms?: number;
  } | null>(null);

  // Execution state
  const [submitting, setSubmitting] = useState(false);
  const [run, setRun] = useState<api.Run | null>(null);
  const [runError, setRunError] = useState<string | null>(null);

  // Load connections on mount
  useEffect(() => {
    let active = true;
    setLoadingConns(true);
    setConnsError(null);

    api
      .connections(ws)
      .then((items) => {
        if (!active) return;
        setConnections(items);
        if (items.length > 0 && !selectedConn) {
          setSelectedConn(items[0]!.name);
        }
      })
      .catch((err) => {
        if (!active) return;
        setConnsError((err as Error).message || "Could not load connections");
      })
      .finally(() => {
        if (active) setLoadingConns(false);
      });

    return () => {
      active = false;
    };
  }, [ws]);

  const activeConnection = connections.find((c) => c.name === selectedConn);

  // Load preview and available tables when connection or source selection changes
  const fetchPreview = async (connName: string, source: { table?: string; query?: string }) => {
    if (!connName) return;
    setPreviewLoading(true);
    setPreviewError(null);
    try {
      const res = await api.testConnection(ws, connName, source);
      if (!res.ok) {
        setPreviewError(res.message || "Could not connect to external source.");
        setPreviewData(null);
      } else {
        if (res.tables && res.tables.length > 0) {
          setAvailableTables(res.tables);
        }
        if (res.columns && res.rows) {
          setPreviewData({
            columns: res.columns,
            rows: res.rows.slice(0, 20),
            latency_ms: res.latency_ms,
          });
        }
      }
    } catch (err) {
      setPreviewError((err as Error).message || "Failed to fetch preview.");
      setPreviewData(null);
    } finally {
      setPreviewLoading(false);
    }
  };

  // Trigger preview on initial connection selection
  useEffect(() => {
    if (selectedConn) {
      const queryParam = sourceKind === "query" ? customQuery : undefined;
      const tableParam = sourceKind === "table" ? tableName : undefined;
      void fetchPreview(selectedConn, { table: tableParam, query: queryParam });
    }
  }, [selectedConn, sourceKind]);

  const handleTableChange = (val: string) => {
    setTableName(val);
    if (!targetTable || targetTable.startsWith("main.default.")) {
      const sanitized = val.replace(/[^a-zA-Z0-9_]/g, "_").toLowerCase();
      setTargetTable(`main.default.${sanitized || "table"}`);
    }
  };

  const parsedTarget = parseTargetTable(targetTable);
  const targetInvalid = Boolean(targetTable.trim() && !parsedTarget);

  const canRun =
    Boolean(selectedConn) &&
    Boolean(targetTable.trim()) &&
    !targetInvalid &&
    (sourceKind === "table" ? Boolean(tableName.trim()) : sourceKind === "query" ? Boolean(customQuery.trim()) : Boolean(endpoint.trim())) &&
    (mode !== "merge" || Boolean(mergeKey.trim())) &&
    !submitting;

  const handleRun = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!canRun) return;

    setSubmitting(true);
    setRunError(null);
    try {
      const source =
        sourceKind === "table"
          ? { tables: [tableName.trim()] }
          : sourceKind === "query"
            ? { query: customQuery.trim() }
            : { endpoint: endpoint.trim() };

      const r = await api.submitIngest(ws, {
        connection: selectedConn,
        source,
        target: targetTable.trim(),
        mode,
        key: mode === "merge" ? mergeKey.trim() : undefined,
      });

      setRun(r);
      toast.success("Ingest job started", `Run ${r.id.slice(0, 8)} created`);
      if (onSuccess) onSuccess(r);
    } catch (err) {
      setRunError((err as Error).message || "Could not submit ingest job.");
      toast.error("Failed to run ingest", (err as Error).message);
    } finally {
      setSubmitting(false);
    }
  };

  if (loadingConns) {
    return (
      <div className="flex h-48 flex-col items-center justify-center gap-2 text-sm text-muted">
        <Loader2 className="size-5 animate-spin text-accent" />
        <span>Loading connections…</span>
      </div>
    );
  }

  if (connsError) {
    return (
      <PageEmpty icon={Cable} title="Could not load connections">
        {connsError}
      </PageEmpty>
    );
  }

  if (connections.length === 0) {
    return (
      <PageEmpty
        icon={Cable}
        title="No database or app connections"
        action={
          <Button variant="primary" onClick={() => go({ screen: "settings", ws, tab: "connections" })}>
            Create connection
          </Button>
        }
      >
        You need at least one database, HTTP API, or S3 connection to bring data in through the egress door.
      </PageEmpty>
    );
  }

  return (
    <div className="flex flex-col gap-5">
      {run ? (
        <div className="rounded-lg border border-border bg-card p-5 space-y-4">
          <div className="flex items-center gap-3">
            <CheckCircle2 className="size-6 text-emerald-500" />
            <div>
              <h3 className="font-semibold text-foreground">Ingest job running</h3>
              <p className="text-xs text-muted">Data is being ingested from {selectedConn} into {targetTable}.</p>
            </div>
          </div>

          <div className="rounded border border-border bg-background/50 p-3 text-xs space-y-1.5 font-mono">
            <div className="flex justify-between">
              <span className="text-muted">Run ID:</span>
              <span className="text-foreground">{run.id}</span>
            </div>
            <div className="flex justify-between">
              <span className="text-muted">Target Table:</span>
              <span className="text-accent">{targetTable}</span>
            </div>
            <div className="flex justify-between">
              <span className="text-muted">Ingest Mode:</span>
              <span className="text-foreground uppercase">{mode}</span>
            </div>
            {mode === "merge" && (
              <div className="flex justify-between">
                <span className="text-muted">Merge Key:</span>
                <span className="text-foreground">{mergeKey}</span>
              </div>
            )}
          </div>

          <div className="flex items-center justify-end gap-2 pt-2">
            {onCancel && (
              <Button variant="secondary" onClick={onCancel}>
                Close
              </Button>
            )}
            <Button variant="primary" onClick={() => go({ screen: "run", ws, id: run.id })}>
              <ExternalLink className="size-3.5" /> View run details
            </Button>
          </div>
        </div>
      ) : (
        <form onSubmit={(e) => void handleRun(e)} className="space-y-4">
          {/* Step 1: Connection */}
          <div>
            <label className="text-xs font-medium text-foreground block mb-1">Source connection</label>
            <div className="flex items-center gap-2">
              <div className="flex-1">
                <Select
                  value={selectedConn}
                  onValueChange={setSelectedConn}
                  options={connections.map((c) => ({
                    value: c.name,
                    label: `${c.name} (${c.kind}${c.database ? ` · ${c.database}` : ""})`,
                  }))}
                />
              </div>
              <Button
                type="button"
                variant="ghost"
                size="sm"
                onClick={() =>
                  void fetchPreview(selectedConn, {
                    table: sourceKind === "table" ? tableName : undefined,
                    query: sourceKind === "query" ? customQuery : undefined,
                  })
                }
                disabled={previewLoading || !selectedConn}
                title="Refresh preview"
              >
                <RefreshCw className={`size-3.5 ${previewLoading ? "animate-spin" : ""}`} />
                Test
              </Button>
            </div>
            {activeConnection && (
              <span className="text-2xs text-muted mt-1 block">
                Host: <span className="font-mono text-foreground">{activeConnection.host}</span>
                {activeConnection.port ? `:${activeConnection.port}` : ""} · Kind:{" "}
                <span className="capitalize">{activeConnection.kind}</span>
              </span>
            )}
          </div>

          {/* Step 2: Source Kind & Details */}
          <div className="rounded-md border border-border p-3 space-y-3 bg-card/50">
            <div className="flex items-center justify-between">
              <label className="text-xs font-semibold text-foreground">Source data</label>
              <div className="flex items-center gap-1 text-xs">
                <button
                  type="button"
                  onClick={() => setSourceKind("table")}
                  className={`px-2 py-0.5 rounded text-xs font-medium cursor-pointer transition-colors ${
                    sourceKind === "table" ? "bg-accent/20 text-accent" : "text-muted hover:text-foreground"
                  }`}
                >
                  Table
                </button>
                <button
                  type="button"
                  onClick={() => setSourceKind("query")}
                  className={`px-2 py-0.5 rounded text-xs font-medium cursor-pointer transition-colors ${
                    sourceKind === "query" ? "bg-accent/20 text-accent" : "text-muted hover:text-foreground"
                  }`}
                >
                  SQL Query
                </button>
                {activeConnection?.kind === "http" && (
                  <button
                    type="button"
                    onClick={() => setSourceKind("endpoint")}
                    className={`px-2 py-0.5 rounded text-xs font-medium cursor-pointer transition-colors ${
                      sourceKind === "endpoint" ? "bg-accent/20 text-accent" : "text-muted hover:text-foreground"
                    }`}
                  >
                    Endpoint
                  </button>
                )}
              </div>
            </div>

            {sourceKind === "table" && (
              <div className="space-y-2">
                <Input
                  required
                  value={tableName}
                  onChange={(e) => handleTableChange(e.target.value)}
                  placeholder="orders"
                  aria-label="Source table"
                />
                {availableTables.length > 0 && (
                  <div className="flex flex-wrap items-center gap-1 text-2xs text-muted">
                    <span>Available tables:</span>
                    {availableTables.map((t) => (
                      <button
                        key={t}
                        type="button"
                        onClick={() => handleTableChange(t)}
                        className={`rounded px-1.5 py-0.5 font-mono cursor-pointer ${
                          tableName === t ? "bg-accent text-accent-foreground font-semibold" : "bg-black/5 dark:bg-white/5 hover:bg-black/10 text-muted"
                        }`}
                      >
                        {t}
                      </button>
                    ))}
                  </div>
                )}
              </div>
            )}

            {sourceKind === "query" && (
              <div className="space-y-1">
                <textarea
                  required
                  rows={3}
                  value={customQuery}
                  onChange={(e) => setCustomQuery(e.target.value)}
                  placeholder="SELECT id, amount, customer_id, created_at FROM orders"
                  className="w-full rounded-md border border-border bg-background p-2 font-mono text-xs text-foreground focus-visible:outline-2 focus-visible:outline-accent"
                  aria-label="SQL query"
                />
                <span className="text-2xs text-muted block">Query executed directly on the source connection.</span>
              </div>
            )}

            {sourceKind === "endpoint" && (
              <div className="space-y-1">
                <Input
                  required
                  value={endpoint}
                  onChange={(e) => setEndpoint(e.target.value)}
                  placeholder="/v1/charges"
                  aria-label="HTTP endpoint"
                />
                <span className="text-2xs text-muted block">Relative API path appended to connection base URL.</span>
              </div>
            )}
          </div>

          {/* Step 3: 20-Row Preview */}
          <div className="rounded-md border border-border bg-card/30 p-3 space-y-2">
            <div className="flex items-center justify-between">
              <div className="flex items-center gap-1.5 text-xs font-semibold text-foreground">
                <Eye className="size-3.5 text-muted" />
                <span>20-row sample preview</span>
              </div>
              <div className="flex items-center gap-2">
                {previewData && (
                  <Badge tone="neutral" className="text-2xs">
                    {previewData.rows.length} rows · {previewData.latency_ms ?? 35}ms
                  </Badge>
                )}
                <Button
                  type="button"
                  variant="ghost"
                  size="sm"
                  disabled={previewLoading || !selectedConn}
                  onClick={() =>
                    void fetchPreview(selectedConn, {
                      table: sourceKind === "table" ? tableName : undefined,
                      query: sourceKind === "query" ? customQuery : undefined,
                    })
                  }
                >
                  {previewLoading ? <Loader2 className="size-3 animate-spin" /> : <RefreshCw className="size-3" />}
                  Fetch preview
                </Button>
              </div>
            </div>

            {previewLoading ? (
              <div className="flex h-28 items-center justify-center gap-2 text-xs text-muted">
                <Loader2 className="size-4 animate-spin text-accent" />
                <span>Fetching 20 sample rows through egress door…</span>
              </div>
            ) : previewError ? (
              <div className="flex items-center gap-2 rounded border border-rose-500/20 bg-rose-500/10 p-2.5 text-xs text-rose-500">
                <AlertTriangle className="size-4 shrink-0" />
                <span>{previewError}</span>
              </div>
            ) : previewData ? (
              <div className="max-h-56 overflow-auto rounded border border-border bg-background">
                <table className="w-full border-collapse text-left font-mono text-2xs">
                  <thead className="sticky top-0 border-b border-border bg-card font-semibold text-foreground">
                    <tr>
                      {previewData.columns.map((col) => (
                        <th key={col} className="px-2.5 py-1.5 whitespace-nowrap">
                          {col}
                        </th>
                      ))}
                    </tr>
                  </thead>
                  <tbody className="divide-y divide-border/50 text-muted">
                    {previewData.rows.map((row, rIdx) => (
                      <tr key={rIdx} className="hover:bg-card-hover/50">
                        {row.map((cell, cIdx) => (
                          <td key={cIdx} className="px-2.5 py-1 whitespace-nowrap">
                            {cell === null ? (
                              <span className="italic opacity-50">null</span>
                            ) : typeof cell === "boolean" ? (
                              cell ? "true" : "false"
                            ) : (
                              String(cell)
                            )}
                          </td>
                        ))}
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>
            ) : (
              <div className="py-4 text-center text-xs text-muted">
                Click "Fetch preview" to inspect sample data from this connection.
              </div>
            )}
          </div>

          {/* Step 4: Target table & Ingest Mode */}
          <div className="grid grid-cols-1 sm:grid-cols-2 gap-3">
            <div>
              <label className="text-xs font-medium text-foreground block mb-1">
                Target table <span className="font-mono text-2xs text-muted">(catalog.schema.table)</span>
              </label>
              <Input
                required
                value={targetTable}
                onChange={(e) => setTargetTable(e.target.value)}
                placeholder="main.default.orders"
                aria-label="Target table"
                className={targetInvalid ? "border-rose-500 focus-visible:outline-rose-500" : ""}
              />
              {targetInvalid && (
                <span className="text-2xs text-rose-500 mt-0.5 block">
                  Must be in catalog.schema.table format.
                </span>
              )}
            </div>

            <div>
              <label className="text-xs font-medium text-foreground block mb-1">Ingest mode</label>
              <Select
                value={mode}
                onValueChange={(v) => setMode(v as "replace" | "append" | "merge")}
                options={[
                  { value: "replace", label: "Replace (overwrite table)" },
                  { value: "append", label: "Append (insert rows)" },
                  { value: "merge", label: "Merge (upsert on key)" },
                ]}
              />
            </div>
          </div>

          {mode === "merge" && (
            <div>
              <label className="text-xs font-medium text-foreground block mb-1">
                Merge / Primary Key <span className="font-mono text-2xs text-muted">(deduplication column)</span>
              </label>
              <Input
                required
                value={mergeKey}
                onChange={(e) => setMergeKey(e.target.value)}
                placeholder="id"
                aria-label="Merge key"
              />
              <span className="text-2xs text-muted mt-0.5 block">
                Column used to match existing records in Iceberg table during upsert.
              </span>
            </div>
          )}

          {runError && (
            <div className="flex items-center gap-2 rounded border border-rose-500/20 bg-rose-500/10 p-2.5 text-xs text-rose-500">
              <XCircle className="size-4 shrink-0" />
              <span>{runError}</span>
            </div>
          )}

          {/* Actions */}
          <div className="flex items-center justify-end gap-2 pt-2">
            {onCancel && (
              <Button type="button" variant="secondary" onClick={onCancel} disabled={submitting}>
                Cancel
              </Button>
            )}
            <Button type="submit" variant="primary" disabled={!canRun || submitting}>
              {submitting ? (
                <>
                  <Loader2 className="size-3.5 animate-spin" /> Starting ingest…
                </>
              ) : (
                <>
                  <Play className="size-3.5" /> Run ingest
                </>
              )}
            </Button>
          </div>
        </form>
      )}
    </div>
  );
}

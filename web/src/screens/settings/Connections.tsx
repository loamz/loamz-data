import {
  Cable,
  CheckCircle2,
  Database,
  FileSpreadsheet,
  Globe,
  HardDrive,
  Loader2,
  Lock,
  Plus,
  RefreshCw,
  Trash2,
  XCircle,
  type LucideIcon,
} from "lucide-react";
import { useState } from "react";
import * as api from "@/api";
import {
  Badge,
  Button,
  DataTable,
  Dialog,
  DialogContent,
  DialogFooter,
  Input,
  PageEmpty,
  Select,
  confirmAction,
  toast,
  type Column,
} from "@/design";
import { when } from "@/format";
import { useLoad } from "@/hooks";

const KIND_INFO: Record<
  api.ConnectionKind,
  { label: string; icon: LucideIcon; defaultPort?: number; hostLabel: string; hostPlaceholder: string; secretLabel: string; secretPlaceholder: string }
> = {
  postgres: {
    label: "PostgreSQL",
    icon: Database,
    defaultPort: 5432,
    hostLabel: "Host",
    hostPlaceholder: "postgres.internal.net",
    secretLabel: "Password",
    secretPlaceholder: "••••••••••••",
  },
  mysql: {
    label: "MySQL",
    icon: Database,
    defaultPort: 3306,
    hostLabel: "Host",
    hostPlaceholder: "mysql.internal.net",
    secretLabel: "Password",
    secretPlaceholder: "••••••••••••",
  },
  http: {
    label: "HTTP API",
    icon: Globe,
    hostLabel: "Base URL",
    hostPlaceholder: "https://api.example.com/v1",
    secretLabel: "API Key or Bearer Token",
    secretPlaceholder: "sk_live_••••••••••••",
  },
  s3: {
    label: "Amazon S3",
    icon: HardDrive,
    hostLabel: "Endpoint or Region",
    hostPlaceholder: "s3.us-east-1.amazonaws.com",
    secretLabel: "Secret Access Key",
    secretPlaceholder: "••••••••••••",
  },
  sheets: {
    label: "Google Sheets",
    icon: FileSpreadsheet,
    hostLabel: "Spreadsheet ID or URL",
    hostPlaceholder: "1BxiMVs0XRA5nFMdKvBdBZjgmUUqptlbs74OgvE2upms",
    secretLabel: "Service Account JSON Key",
    secretPlaceholder: '{"type": "service_account", ...}',
  },
};

export function Connections({ ws, admin = true }: { ws: string; admin?: boolean }) {
  const list = useLoad(() => api.connections(ws), ws);
  const [creating, setCreating] = useState(false);
  const [filter, setFilter] = useState("");
  const [testingName, setTestingName] = useState<string | null>(null);
  const [testResults, setTestResults] = useState<Record<string, { ok: boolean; message: string; at: number }>>({});

  // Creation form state
  const [kind, setKind] = useState<api.ConnectionKind>("postgres");
  const [name, setName] = useState("");
  const [host, setHost] = useState("");
  const [port, setPort] = useState<number | undefined>(5432);
  const [database, setDatabase] = useState("");
  const [username, setUsername] = useState("");
  const [secret, setSecret] = useState("");
  const [allowedHosts, setAllowedHosts] = useState("");
  const [saving, setSaving] = useState(false);

  if (!admin) {
    return (
      <PageEmpty icon={Lock} title="Only admins can manage connections">
        Ask a workspace administrator to manage outside database and app connections.
      </PageEmpty>
    );
  }

  if (list.error) {
    return (
      <PageEmpty icon={Cable} title="Could not load connections">
        {list.error.message}
      </PageEmpty>
    );
  }

  const handleTest = async (c: api.Connection) => {
    setTestingName(c.name);
    try {
      const res = await api.testConnection(ws, c.name);
      const msg = res.message || (res.ok ? `Connected in ${res.latency_ms ?? 0}ms` : "Connection failed");
      setTestResults((prev) => ({ ...prev, [c.name]: { ok: res.ok, message: msg, at: Date.now() } }));
      if (res.ok) {
        toast.success(`Tested ${c.name}`, msg);
      } else {
        toast.error(`Test failed for ${c.name}`, msg);
      }
      list.reload();
    } catch (err) {
      const msg = (err as Error).message || "Could not test connection";
      setTestResults((prev) => ({ ...prev, [c.name]: { ok: false, message: msg, at: Date.now() } }));
      toast.error(`Test error: ${c.name}`, msg);
    } finally {
      setTestingName(null);
    }
  };

  const handleDelete = async (c: api.Connection) => {
    const hasDependents = c.used_by && c.used_by.length > 0;
    const warning = hasDependents
      ? `Warning: This connection is currently used by ${c.used_by!.join(", ")}. Deleting it will cause those pipelines or jobs to fail.`
      : "This connection will be permanently removed. Jobs can no longer connect through it.";

    const ok = await confirmAction({
      title: `Delete ${c.name}?`,
      description: warning,
      confirmLabel: "Delete connection",
      danger: true,
    });
    if (!ok) return;

    try {
      await api.deleteConnection(ws, c.name);
      toast.success(`Deleted ${c.name}`);
      list.reload();
    } catch (err) {
      toast.error("Could not delete connection", (err as Error).message);
    }
  };

  const handleCreate = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!name.trim() || !host.trim() || !secret.trim()) return;

    setSaving(true);
    try {
      const parsedHosts = allowedHosts
        .split(",")
        .map((h) => h.trim())
        .filter(Boolean);

      await api.createConnection(ws, {
        name: name.trim(),
        kind,
        host: host.trim(),
        port: port || undefined,
        database: database.trim() || undefined,
        username: username.trim() || undefined,
        secret: secret.trim(),
        allowed_hosts: parsedHosts.length > 0 ? parsedHosts : [host.trim()],
      });

      toast.success(`Connection ${name.trim()} created`);
      setCreating(false);
      resetForm();
      list.reload();
    } catch (err) {
      toast.error("Could not create connection", (err as Error).message);
    } finally {
      setSaving(false);
    }
  };

  const resetForm = () => {
    setName("");
    setHost("");
    setPort(5432);
    setDatabase("");
    setUsername("");
    setSecret("");
    setAllowedHosts("");
    setKind("postgres");
  };

  const onKindChange = (newKind: api.ConnectionKind) => {
    setKind(newKind);
    setPort(KIND_INFO[newKind].defaultPort);
  };

  const rows = (list.data ?? []).filter((c) => {
    if (!filter.trim()) return true;
    const q = filter.trim().toLowerCase();
    return c.name.toLowerCase().includes(q) || c.host.toLowerCase().includes(q) || c.kind.toLowerCase().includes(q);
  });

  const columns: Column<api.Connection>[] = [
    {
      key: "name",
      header: "Name",
      width: "fill",
      cell: (c) => {
        const Icon = KIND_INFO[c.kind]?.icon ?? Cable;
        return (
          <div className="flex items-center gap-2">
            <Icon className="size-4 shrink-0 text-muted" aria-hidden />
            <div className="flex flex-col">
              <span className="font-medium text-foreground">{c.name}</span>
              {c.database && <span className="font-mono text-2xs text-muted">{c.database}</span>}
            </div>
          </div>
        );
      },
    },
    {
      key: "kind",
      header: "Kind",
      cell: (c) => <Badge tone="neutral">{KIND_INFO[c.kind]?.label ?? c.kind}</Badge>,
    },
    {
      key: "host",
      header: "Host",
      cell: (c) => (
        <span className="font-mono text-xs text-muted">
          {c.host}
          {c.port ? `:${c.port}` : ""}
        </span>
      ),
    },
    {
      key: "last_tested",
      header: "Last tested",
      cell: (c) => {
        const isTesting = testingName === c.name;
        const recentResult = testResults[c.name];
        const isOk = recentResult ? recentResult.ok : c.status === "ok";

        return (
          <div className="flex items-center gap-1.5 text-xs">
            {isTesting ? (
              <span className="flex items-center gap-1 text-muted">
                <Loader2 className="size-3 animate-spin text-accent" /> Testing…
              </span>
            ) : c.last_tested_ms || recentResult ? (
              <>
                {isOk ? (
                  <CheckCircle2 className="size-3.5 text-emerald-500 shrink-0" aria-label="Connection healthy" />
                ) : (
                  <XCircle className="size-3.5 text-rose-500 shrink-0" aria-label="Connection failed" />
                )}
                <span className="text-muted">{when(recentResult?.at ?? c.last_tested_ms!)}</span>
              </>
            ) : (
              <span className="text-muted">Never</span>
            )}
          </div>
        );
      },
    },
    {
      key: "used_by",
      header: "Used by",
      cell: (c) => {
        const uses = c.used_by ?? [];
        if (uses.length === 0) return <span className="text-xs text-muted">—</span>;
        return (
          <div className="flex flex-wrap gap-1">
            {uses.slice(0, 2).map((u) => (
              <span key={u} className="rounded bg-black/5 dark:bg-white/5 px-1.5 py-0.5 text-2xs font-mono text-muted">
                {u}
              </span>
            ))}
            {uses.length > 2 && <span className="text-2xs text-muted">+{uses.length - 2} more</span>}
          </div>
        );
      },
    },
    {
      key: "actions",
      header: "",
      align: "right",
      cell: (c) => (
        <div className="flex items-center justify-end gap-1" onClick={(e) => e.stopPropagation()}>
          <Button
            variant="ghost"
            size="sm"
            disabled={testingName === c.name}
            onClick={() => void handleTest(c)}
            title="Test connectivity to this host"
          >
            {testingName === c.name ? <Loader2 className="size-3.5 animate-spin" /> : <RefreshCw className="size-3.5" />}
            Test
          </Button>
          <Button
            variant="ghost"
            size="icon-sm"
            aria-label={`Delete ${c.name}`}
            onClick={() => void handleDelete(c)}
          >
            <Trash2 className="size-3.5" />
          </Button>
        </div>
      ),
    },
  ];

  return (
    <div className="flex flex-col gap-4">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div>
          <h2 className="text-base font-semibold">Connections</h2>
          <p className="text-sm text-muted">
            Manage connections to outside databases, SaaS APIs, and object stores. Secrets are write-only, stored in the vault, and never exposed.
          </p>
        </div>
        <Button variant="primary" onClick={() => setCreating(true)}>
          <Plus className="size-4" /> New connection
        </Button>
      </div>

      <DataTable
        columns={columns}
        rows={rows}
        rowKey={(c) => c.name}
        filter={filter}
        onFilter={setFilter}
        count={list.data ? `${rows.length} connection${rows.length === 1 ? "" : "s"}` : "Loading…"}
        empty={list.data ? "No connections yet. Add a database or app connection to ingest data into your lake." : "Loading…"}
      />

      <Dialog open={creating} onOpenChange={(open) => !open && setCreating(false)}>
        <DialogContent
          title="New connection"
          description="Connect to an external database or app for secure ingestion through the egress door."
          className="max-w-lg"
        >
          <form className="mt-4 space-y-4" onSubmit={(e) => void handleCreate(e)}>
            <div>
              <label className="text-xs font-medium text-foreground block mb-1">Connection kind</label>
              <Select
                value={kind}
                onValueChange={(v) => onKindChange(v as api.ConnectionKind)}
                options={[
                  { value: "postgres", label: "PostgreSQL" },
                  { value: "mysql", label: "MySQL" },
                  { value: "http", label: "HTTP API (REST)" },
                  { value: "s3", label: "Amazon S3 / S3-Compatible" },
                  { value: "sheets", label: "Google Sheets" },
                ]}
              />
            </div>

            <div>
              <label className="text-xs font-medium text-foreground block mb-1">Connection name</label>
              <Input
                required
                value={name}
                onChange={(e) => setName(e.target.value)}
                placeholder="prod_db_replica"
                aria-label="Connection name"
                autoComplete="off"
              />
              <span className="text-2xs text-muted mt-0.5 block">Unique name used to reference this connection in jobs and pipelines.</span>
            </div>

            <div className="grid grid-cols-1 sm:grid-cols-3 gap-2">
              <div className="sm:col-span-2">
                <label className="text-xs font-medium text-foreground block mb-1">{KIND_INFO[kind].hostLabel}</label>
                <Input
                  required
                  value={host}
                  onChange={(e) => setHost(e.target.value)}
                  placeholder={KIND_INFO[kind].hostPlaceholder}
                  aria-label={KIND_INFO[kind].hostLabel}
                  autoComplete="off"
                />
              </div>
              {KIND_INFO[kind].defaultPort !== undefined && (
                <div>
                  <label className="text-xs font-medium text-foreground block mb-1">Port</label>
                  <Input
                    type="number"
                    value={port ?? ""}
                    onChange={(e) => setPort(e.target.value ? Number(e.target.value) : undefined)}
                    placeholder={String(KIND_INFO[kind].defaultPort)}
                    aria-label="Port"
                  />
                </div>
              )}
            </div>

            {(kind === "postgres" || kind === "mysql") && (
              <div className="grid grid-cols-1 sm:grid-cols-2 gap-2">
                <div>
                  <label className="text-xs font-medium text-foreground block mb-1">Database name</label>
                  <Input
                    value={database}
                    onChange={(e) => setDatabase(e.target.value)}
                    placeholder="production"
                    aria-label="Database name"
                    autoComplete="off"
                  />
                </div>
                <div>
                  <label className="text-xs font-medium text-foreground block mb-1">Username</label>
                  <Input
                    value={username}
                    onChange={(e) => setUsername(e.target.value)}
                    placeholder="loamz_reader"
                    aria-label="Username"
                    autoComplete="off"
                  />
                </div>
              </div>
            )}

            {kind === "s3" && (
              <div className="grid grid-cols-1 sm:grid-cols-2 gap-2">
                <div>
                  <label className="text-xs font-medium text-foreground block mb-1">Bucket</label>
                  <Input
                    value={database}
                    onChange={(e) => setDatabase(e.target.value)}
                    placeholder="my-company-data"
                    aria-label="S3 Bucket"
                    autoComplete="off"
                  />
                </div>
                <div>
                  <label className="text-xs font-medium text-foreground block mb-1">Access Key ID</label>
                  <Input
                    value={username}
                    onChange={(e) => setUsername(e.target.value)}
                    placeholder="access-key-id"
                    aria-label="Access Key ID"
                    autoComplete="off"
                  />
                </div>
              </div>
            )}

            {kind === "sheets" && (
              <div>
                <label className="text-xs font-medium text-foreground block mb-1">Service Account Email</label>
                <Input
                  value={username}
                  onChange={(e) => setUsername(e.target.value)}
                  placeholder="data-reader@project.iam.gserviceaccount.com"
                  aria-label="Service Account Email"
                  autoComplete="off"
                />
              </div>
            )}

            <div>
              <div className="flex items-center justify-between mb-1">
                <label className="text-xs font-medium text-foreground">{KIND_INFO[kind].secretLabel}</label>
                <span className="text-2xs text-muted flex items-center gap-1">
                  <Lock className="size-3" /> Write-only (saved to vault)
                </span>
              </div>
              <Input
                required
                type="password"
                value={secret}
                onChange={(e) => setSecret(e.target.value)}
                placeholder={KIND_INFO[kind].secretPlaceholder}
                aria-label={KIND_INFO[kind].secretLabel}
                autoComplete="new-password"
              />
            </div>

            <div>
              <label className="text-xs font-medium text-foreground block mb-1">Allowed egress hosts (optional)</label>
              <Input
                value={allowedHosts}
                onChange={(e) => setAllowedHosts(e.target.value)}
                placeholder={host.trim() || "db.example.com, replica.example.com"}
                aria-label="Allowed hosts"
                autoComplete="off"
              />
              <span className="text-2xs text-muted mt-0.5 block">Comma-separated hostnames allowed through the runner egress door.</span>
            </div>

            <DialogFooter>
              <Button type="button" variant="secondary" onClick={() => setCreating(false)}>
                Cancel
              </Button>
              <Button type="submit" variant="primary" disabled={saving || !name.trim() || !host.trim() || !secret.trim()}>
                {saving ? "Creating…" : "Create connection"}
              </Button>
            </DialogFooter>
          </form>
        </DialogContent>
      </Dialog>
    </div>
  );
}

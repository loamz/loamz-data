import { useEffect, useMemo, useState } from "react";
import {
  ChevronDown,
  ChevronRight,
  FileCode,
  MoreHorizontal,
  Pause,
  Play,
  Plus,
  RotateCw,
  Search,
  Trash2,
  Upload,
  Star,
  Workflow,
} from "lucide-react";
import {
  Badge,
  Body,
  Button,
  Dialog,
  DialogContent,
  DialogFooter,
  Input,
  Menu,
  MenuContent,
  MenuItem,
  MenuTrigger,
  ObjectHeader,
  PageEmpty,
  Select,
  Textarea,
  confirmAction,
  toast,
} from "@/design";
import * as api from "@/api";
import type { PipelineSummary, Schedule } from "@/api";
import { IngestWizard } from "@/components/IngestWizard";
import { Principal } from "@/components/Principal";
import { PipelineNewDialog } from "@/components/pipelines/PipelineNewDialog";
import {
  nextRunToEnglish,
  pipelineScheduleToEnglish,
} from "@/components/pipelines/PipelineBits";
import { cadenceToEnglish } from "@/cron";
import { when } from "@/format";
import { useLoad } from "@/hooks";
import { go } from "@/route";

type UnifiedRow = {
  kind: "pipeline" | "job";
  id: string;
  name: string;
  path: string;
  paused: boolean;
  starting: boolean;
  scheduleLabel: string;
  owner: string;
  nextRunLabel: string;
  recentRuns: api.PipelineLastRun[];
  /** Runs that failed in the last 24 hours. */
  failed24: number;
  tags: string[];
  raw: PipelineSummary | Schedule;
};

function recentDotColor(state: api.PipelineRunState): string {
  switch (state) {
    case "success":
      return "bg-emerald-500";
    case "failed":
      return "bg-rose-500";
    case "running":
    case "queued":
      return "bg-amber-500 animate-pulse";
    default:
      return "bg-zinc-400";
  }
}

function isMine(owner: string, me?: api.Me | null): boolean {
  if (!me) return false;
  return owner === me.subject || owner === `user:${me.subject}`;
}

function OneStepJobDialog({
  ws,
  onClose,
  onCreated,
}: {
  ws: string;
  onClose: () => void;
  onCreated: (id: string) => void;
}) {
  const [name, setName] = useState("");
  const [schema, setSchema] = useState("");
  const [schemaOptions, setSchemaOptions] = useState<{ value: string; label: string }[]>([]);
  const [loaded, setLoaded] = useState(false);
  const [stepKind, setStepKind] = useState<"sql" | "job">("sql");
  const [sql, setSql] = useState("SELECT 1 AS ok");
  const [file, setFile] = useState("");
  const [schedule, setSchedule] = useState("");
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    let live = true;
    void (async () => {
      try {
        const cats = await api.list(ws, "");
        if (!live) return;
        const opts: { value: string; label: string }[] = [];
        for (const cat of cats) {
          if (cat.name === "workspace" || cat.name === "system") continue;
          const scs = await api.list(ws, cat.id);
          if (!live) return;
          for (const sc of scs) {
            if (sc.kind !== "schema") continue;
            opts.push({ value: sc.id, label: `${cat.name}.${sc.name}` });
          }
        }
        if (live) {
          setSchemaOptions(opts);
          setSchema(opts[0]?.value ?? "");
          setLoaded(true);
        }
      } catch {
        if (live) {
          setSchemaOptions([]);
          setSchema("");
          setLoaded(true);
        }
      }
    })();
    return () => {
      live = false;
    };
  }, [ws]);

  const validName = /^[a-z][a-z0-9_]{0,62}$/.test(name.trim());
  const validStep = stepKind === "sql" ? sql.trim().length > 0 : file.trim().length > 0;

  const handleCreate = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!validName || !schema || !validStep) return;
    setBusy(true);
    try {
      const def: api.PipelineDefinition = {
        schedule: schedule.trim() || null,
        steps: [
          stepKind === "sql"
            ? { id: "run", kind: "sql", sql: sql.trim() }
            : { id: "run", kind: "job", file: file.trim() },
        ],
      };
      const res = await api.createPipeline(ws, schema, name.trim(), def);
      toast.success("Job created");
      onCreated(res.id);
    } catch (err) {
      toast.error("Could not create job", (err as Error).message);
    } finally {
      setBusy(false);
    }
  };

  return (
    <Dialog open onOpenChange={(o) => !o && onClose()}>
      <DialogContent
        title="New job"
        description="Creates a single-step pipeline for a SQL statement or Workspace file."
      >
        {loaded && schemaOptions.length === 0 ? (
          <div className="mt-4 space-y-4">
            <p className="text-sm text-muted">
              Create a catalog first. The built-in <span className="font-mono text-foreground">workspace</span> and{" "}
              <span className="font-mono text-foreground">system</span> catalogs are managed by Loamz.
            </p>
            <DialogFooter>
              <Button type="button" variant="secondary" onClick={onClose}>
                Cancel
              </Button>
              <Button
                type="button"
                variant="primary"
                onClick={() => {
                  onClose();
                  go({ screen: "catalog", ws, id: null });
                }}
              >
                Open Catalog
              </Button>
            </DialogFooter>
          </div>
        ) : (
          <form className="mt-4 space-y-3" onSubmit={(e) => void handleCreate(e)}>
            {schemaOptions.length > 0 && (
              <div className="space-y-1">
                <label className="text-xs font-medium text-foreground">Target schema</label>
                <Select
                  value={schema}
                  onValueChange={setSchema}
                  options={schemaOptions}
                  aria-label="Target schema"
                />
              </div>
            )}
            <div className="space-y-1">
              <label className="text-xs font-medium text-foreground">Job name</label>
              <Input
                autoFocus
                value={name}
                onChange={(e) => setName(e.target.value)}
                placeholder="daily_check"
                aria-label="Job name"
              />
              <p className="text-2xs text-muted">
                Lowercase letters, numbers, and underscores.
              </p>
            </div>
            <div className="space-y-1">
              <label className="text-xs font-medium text-foreground">Step type</label>
              <Select
                value={stepKind}
                onValueChange={(v) => setStepKind(v as "sql" | "job")}
                aria-label="Step type"
                options={[
                  { value: "sql", label: "SQL statement" },
                  { value: "job", label: "Workspace file (Python / SQL)" },
                ]}
              />
            </div>
            {stepKind === "sql" ? (
              <div className="space-y-1">
                <label className="text-xs font-medium text-foreground">SQL</label>
                <Textarea
                  rows={3}
                  value={sql}
                  onChange={(e) => setSql(e.target.value)}
                  aria-label="SQL statement"
                  className="font-mono text-xs"
                />
              </div>
            ) : (
              <div className="space-y-1">
                <label className="text-xs font-medium text-foreground">File path</label>
                <Input
                  value={file}
                  onChange={(e) => setFile(e.target.value)}
                  placeholder="Home/clean.py"
                  aria-label="File path"
                />
              </div>
            )}
            <div className="space-y-1">
              <label className="text-xs font-medium text-foreground">Schedule (optional cron)</label>
              <Input
                value={schedule}
                onChange={(e) => setSchedule(e.target.value)}
                placeholder="0 9 * * * (leave blank for manual)"
                aria-label="Cron schedule"
              />
            </div>
            <DialogFooter>
              <Button type="button" variant="secondary" onClick={onClose}>
                Cancel
              </Button>
              <Button type="submit" variant="primary" disabled={busy || !validName || !schema || !validStep}>
                Create
              </Button>
            </DialogFooter>
          </form>
        )}
      </DialogContent>
    </Dialog>
  );
}

export function PipelinesList({
  ws,
  me,
}: {
  ws: string;
  me?: api.Me | null;
}) {
  const filterKey = `loamz.pipelines.filters.${ws}`;
  const [filterText, setFilterText] = useState(() => {
    try {
      return JSON.parse(sessionStorage.getItem(filterKey) ?? "{}").q ?? "";
    } catch {
      return "";
    }
  });
  const [typeFilter, setTypeFilter] = useState<"all" | "job" | "pipeline">(() => {
    try {
      return JSON.parse(sessionStorage.getItem(filterKey) ?? "{}").type ?? "all";
    } catch {
      return "all";
    }
  });
  const [stateFilter, setStateFilter] = useState<"all" | "failed" | "mine" | "active" | "paused" | "favorites">(() => {
    try {
      return JSON.parse(sessionStorage.getItem(filterKey) ?? "{}").state ?? "all";
    } catch {
      return "all";
    }
  });
  const [creatingPipeline, setCreatingPipeline] = useState(false);
  const [creatingJob, setCreatingJob] = useState(false);
  const [ingesting, setIngesting] = useState(false);
  const [createOpen, setCreateOpen] = useState(() => {
    try {
      return localStorage.getItem("loamz.pipelines.seen") !== "1";
    } catch {
      return true;
    }
  });
  const [actionBusyId, setActionBusyId] = useState<string | null>(null);

  useEffect(() => {
    try {
      sessionStorage.setItem(filterKey, JSON.stringify({ q: filterText, type: typeFilter, state: stateFilter }));
    } catch {
      /* ignore */
    }
  }, [filterKey, filterText, typeFilter, stateFilter]);

  useEffect(() => {
    try {
      localStorage.setItem("loamz.pipelines.seen", "1");
    } catch {
      /* ignore */
    }
  }, []);

  const pipelinesLoad = useLoad(() => api.listPipelines(ws), ws);
  const schedulesLoad = useLoad(() => api.schedules(ws), ws);

  const reloadAll = () => {
    pipelinesLoad.reload();
    schedulesLoad.reload();
  };

  const anyStarting = (pipelinesLoad.data ?? []).some((p) => p.state === "starting");
  useEffect(() => {
    if (!anyStarting) return;
    const t = setInterval(() => pipelinesLoad.reload(), 3000);
    return () => clearInterval(t);
  }, [anyStarting, pipelinesLoad]);

  const rows: UnifiedRow[] = useMemo(() => {
    const pRows: UnifiedRow[] = (pipelinesLoad.data ?? []).map((p) => {
      // The newest state is the last run (it knows when it started); the older ones are only states.
      const recent: api.PipelineLastRun[] = p.recent_runs?.length
        ? p.recent_runs.map((state, i) => (i === 0 && p.last_run ? { ...p.last_run, state } : { id: `${p.id}-${i}`, state, started_ms: 0, duration_ms: 0 }))
        : p.last_run
          ? [p.last_run]
          : [];
      return {
        kind: p.steps <= 1 ? "job" : "pipeline",
        id: p.id,
        name: p.name,
        path: p.path,
        paused: p.paused,
        starting: p.state === "starting",
        scheduleLabel: pipelineScheduleToEnglish(p.schedule, p.paused),
        owner: p.owner,
        nextRunLabel: nextRunToEnglish(p.next_run_ms, p.paused),
        recentRuns: recent.slice(0, 5),
        failed24: p.failed_runs_24h ?? 0,
        tags: p.tags ?? [],
        raw: p,
      };
    });
    const jRows: UnifiedRow[] = (schedulesLoad.data ?? []).map((s) => ({
      kind: "job",
      id: s.id,
      name: s.name,
      path: s.last_error || s.description || "Legacy schedule",
      paused: s.state !== "active",
      starting: false,
      scheduleLabel: cadenceToEnglish(s.cadence_kind, s.cadence),
      owner: s.owner,
      nextRunLabel: s.state === "active" && s.next_run_ms > 0 ? when(s.next_run_ms) : "Paused",
      recentRuns: [],
      failed24: 0,
      tags: [],
      raw: s,
    }));
    return [...pRows, ...jRows].sort((a, b) => a.name.localeCompare(b.name));
  }, [pipelinesLoad.data, schedulesLoad.data]);

  const summary = useMemo(() => {
    let running = 0;
    let failed = 0;
    for (const r of rows) {
      const latest = r.recentRuns[0];
      if (latest?.state === "running" || latest?.state === "queued") running += 1;
      if (latest?.state === "failed" || r.failed24 > 0) failed += 1;
    }
    return { total: rows.length, running, failed };
  }, [rows]);

  // Favourites are this person's own, on this browser: a convenience, nothing anyone else sees.
  const favKey = `loamz.pipelines.favorites.${ws}`;
  const [favorites, setFavorites] = useState<string[]>(() => {
    try {
      return JSON.parse(localStorage.getItem(favKey) ?? "[]") as string[];
    } catch {
      return [];
    }
  });
  const toggleFavorite = (id: string) =>
    setFavorites((was) => {
      const next = was.includes(id) ? was.filter((x) => x !== id) : [...was, id];
      try {
        localStorage.setItem(favKey, JSON.stringify(next));
      } catch {
        /* a private window keeps them for this visit only */
      }
      return next;
    });
  const [tag, setTag] = useState("");
  const allTags = useMemo(() => [...new Set(rows.flatMap((r) => r.tags))].sort(), [rows]);

  const filtered = useMemo(() => {
    const q = filterText.trim().toLowerCase();
    return rows.filter((r) => {
      if (typeFilter !== "all" && r.kind !== typeFilter) return false;
      if (tag && !r.tags.includes(tag)) return false;
      if (stateFilter === "favorites" && !favorites.includes(r.id)) return false;
      // "Failed" is what an engineer asks in the morning: did anything fail lately, even if a later run went well.
      if (stateFilter === "failed" && r.recentRuns[0]?.state !== "failed" && r.failed24 === 0) return false;
      if (stateFilter === "mine" && !isMine(r.owner, me)) return false;
      if (stateFilter === "active" && r.paused) return false;
      if (stateFilter === "paused" && !r.paused) return false;
      if (!q) return true;
      return r.name.toLowerCase().includes(q) || r.path.toLowerCase().includes(q) || r.tags.some((t) => t.includes(q));
    });
  }, [rows, filterText, typeFilter, stateFilter, me, tag, favorites]);

  const isPipelineRecord = (row: UnifiedRow): boolean => "steps" in row.raw;

  const handleRunNow = async (row: UnifiedRow) => {
    setActionBusyId(`run-${row.kind}-${row.id}`);
    try {
      if (isPipelineRecord(row)) {
        await api.runPipeline(ws, row.id);
        toast.success("Run requested", `Started execution for ${row.name}`);
      } else {
        await api.runSchedule(ws, row.id);
        toast.success("Job run requested", row.name);
      }
      reloadAll();
    } catch (err: any) {
      if (err?.status === 409 || err?.message?.includes("paused") || err?.message?.includes("409")) {
        toast.error("Cannot run right now", (err as Error).message || "Resume it before triggering a run.");
      } else {
        toast.error("Could not start run", (err as Error).message);
      }
    } finally {
      setActionBusyId(null);
    }
  };

  const handleTogglePause = async (row: UnifiedRow) => {
    setActionBusyId(`pause-${row.kind}-${row.id}`);
    try {
      if (isPipelineRecord(row)) {
        if (row.paused) {
          await api.resumePipeline(ws, row.id);
          toast.success("Resumed", row.name);
        } else {
          await api.pausePipeline(ws, row.id);
          toast.success("Paused", row.name);
        }
      } else {
        if (row.paused) {
          await api.resumeSchedule(ws, row.id);
          toast.success("Job resumed", row.name);
        } else {
          await api.pauseSchedule(ws, row.id);
          toast.success("Job paused", row.name);
        }
      }
      reloadAll();
    } catch (err) {
      toast.error("Could not update state", (err as Error).message);
    } finally {
      setActionBusyId(null);
    }
  };

  const handleDeleteLegacyJob = async (row: UnifiedRow) => {
    if (isPipelineRecord(row)) return;
    const ok = await confirmAction({
      title: "Delete job?",
      description: `Delete "${row.name}"? It will no longer run automatically.`,
      confirmLabel: "Delete",
      danger: true,
    });
    if (!ok) return;
    try {
      await api.deleteSchedule(ws, row.id);
      toast.success("Job deleted");
      reloadAll();
    } catch (err) {
      toast.error("Could not delete job", (err as Error).message);
    }
  };

  const openRow = (row: UnifiedRow) => {
    if (isPipelineRecord(row)) {
      go({ screen: "pipeline", ws, id: row.id });
    } else {
      go({ screen: "job", ws, id: row.id });
    }
  };

  const loading = (pipelinesLoad.loading && !pipelinesLoad.data) || (schedulesLoad.loading && !schedulesLoad.data);
  const error = pipelinesLoad.error ?? schedulesLoad.error;

  return (
    <Body>
      <ObjectHeader
        icon={Workflow}
        title="Pipelines"
        tools={
          rows.length > 0 ? (
            <div className="flex items-center gap-2 pl-2 text-xs text-muted">
              <span>{summary.total} total</span>
              {summary.running > 0 && (
                <>
                  <span aria-hidden>·</span>
                  <span className="text-foreground">{summary.running} running</span>
                </>
              )}
              {summary.failed > 0 && (
                <>
                  <span aria-hidden>·</span>
                  <button
                    type="button"
                    onClick={() => setStateFilter(stateFilter === "failed" ? "all" : "failed")}
                    className="cursor-pointer font-medium text-danger hover:underline"
                  >
                    {summary.failed} failed lately
                  </button>
                </>
              )}
            </div>
          ) : undefined
        }
        actions={
          <Menu>
            <MenuTrigger asChild>
              <Button variant="primary">
                <Plus className="size-4" /> Create
              </Button>
            </MenuTrigger>
            <MenuContent align="end">
              <MenuItem onSelect={() => setCreatingPipeline(true)}>
                <Workflow className="size-4" /> ETL pipeline
              </MenuItem>
              <MenuItem onSelect={() => setCreatingJob(true)}>
                <FileCode className="size-4" /> Job (1-step)
              </MenuItem>
              <MenuItem onSelect={() => setIngesting(true)}>
                <Upload className="size-4" /> Ingestion pipeline
              </MenuItem>
            </MenuContent>
          </Menu>
        }
      />

      {/* Collapsible Create new strip */}
      <div className="space-y-2">
        <button
          type="button"
          onClick={() => setCreateOpen((v) => !v)}
          className="inline-flex cursor-pointer items-center gap-1.5 text-xs font-medium text-muted hover:text-foreground"
        >
          {createOpen ? <ChevronDown className="size-3.5" /> : <ChevronRight className="size-3.5" />}
          <span>Create new</span>
        </button>
        {createOpen && (
          <div className="grid gap-3 sm:grid-cols-3">
            <button
              type="button"
              onClick={() => setIngesting(true)}
              className="flex cursor-pointer items-start gap-3 rounded-xl border border-border bg-card p-3.5 text-left transition-colors hover:border-border-hover"
            >
              <span className="flex size-8 shrink-0 items-center justify-center rounded-lg border border-border bg-card-hover text-foreground">
                <Upload className="size-4" aria-hidden />
              </span>
              <div className="min-w-0">
                <p className="text-sm font-medium text-foreground">Ingestion pipeline</p>
                <p className="mt-0.5 text-xs text-muted">Ingest files or tables on a schedule</p>
              </div>
            </button>
            <button
              type="button"
              onClick={() => setCreatingPipeline(true)}
              className="flex cursor-pointer items-start gap-3 rounded-xl border border-border bg-card p-3.5 text-left transition-colors hover:border-border-hover"
            >
              <span className="flex size-8 shrink-0 items-center justify-center rounded-lg border border-border bg-card-hover text-foreground">
                <Workflow className="size-4" aria-hidden />
              </span>
              <div className="min-w-0">
                <p className="text-sm font-medium text-foreground">ETL pipeline</p>
                <p className="mt-0.5 text-xs text-muted">Multi-step DAG with dependencies</p>
              </div>
            </button>
            <button
              type="button"
              onClick={() => setCreatingJob(true)}
              className="flex cursor-pointer items-start gap-3 rounded-xl border border-border bg-card p-3.5 text-left transition-colors hover:border-border-hover"
            >
              <span className="flex size-8 shrink-0 items-center justify-center rounded-lg border border-border bg-card-hover text-foreground">
                <FileCode className="size-4" aria-hidden />
              </span>
              <div className="min-w-0">
                <p className="text-sm font-medium text-foreground">Job</p>
                <p className="mt-0.5 text-xs text-muted">Single-step SQL statement or Workspace file</p>
              </div>
            </button>
          </div>
        )}
      </div>

      {error ? (
        <PageEmpty icon={Workflow} title="Could not load pipelines">
          <p className="mb-4">{error.message}</p>
          <Button variant="secondary" onClick={reloadAll}>
            <RotateCw className="size-4" /> Try again
          </Button>
        </PageEmpty>
      ) : loading ? (
        <div className="py-16 text-center text-sm text-muted">Loading pipelines…</div>
      ) : rows.length === 0 ? (
        <PageEmpty
          icon={Workflow}
          title="No jobs or pipelines yet"
          action={
            <div className="flex flex-wrap items-center justify-center gap-2">
              <Button variant="primary" onClick={() => setCreatingPipeline(true)}>
                <Plus className="size-4" /> New pipeline
              </Button>
              <Button variant="secondary" onClick={() => setCreatingJob(true)}>
                <FileCode className="size-4" /> New job
              </Button>
            </div>
          }
        >
          Create a single-step job or a multi-step DAG pipeline to automate work in this workspace.
        </PageEmpty>
      ) : (
        <div className="space-y-4">
          <div className="flex flex-wrap items-center justify-between gap-2">
            <div className="flex flex-wrap items-center gap-2">
              <div className="relative w-full sm:w-64">
                <Search className="pointer-events-none absolute left-2.5 top-1/2 size-4 -translate-y-1/2 text-muted" aria-hidden />
                <Input
                  className="pl-9 text-xs"
                  placeholder="Filter by name…"
                  value={filterText}
                  onChange={(e) => setFilterText(e.target.value)}
                  aria-label="Filter pipelines"
                />
              </div>

              <div className="inline-flex items-center rounded-lg border border-border bg-background p-0.5 text-xs">
                {(
                  [
                    { value: "all", label: "All" },
                    { value: "job", label: "Jobs" },
                    { value: "pipeline", label: "Pipelines" },
                  ] as const
                ).map((opt) => (
                  <button
                    key={opt.value}
                    type="button"
                    onClick={() => setTypeFilter(opt.value)}
                    className={`cursor-pointer rounded-md px-2.5 py-1 font-medium transition-colors ${
                      typeFilter === opt.value ? "bg-card text-foreground shadow-sm" : "text-muted hover:text-foreground"
                    }`}
                  >
                    {opt.label}
                  </button>
                ))}
              </div>

              <div className="inline-flex items-center rounded-lg border border-border bg-background p-0.5 text-xs">
                {(
                  [
                    { value: "all", label: "All states" },
                    { value: "failed", label: "Failed" },
                    { value: "active", label: "Active" },
                    { value: "paused", label: "Paused" },
                    { value: "mine", label: "Mine" },
                    { value: "favorites", label: "Favorites" },
                  ] as const
                ).map((opt) => (
                  <button
                    key={opt.value}
                    type="button"
                    onClick={() => setStateFilter(opt.value)}
                    className={`cursor-pointer rounded-md px-2.5 py-1 font-medium transition-colors ${
                      stateFilter === opt.value ? "bg-card text-foreground shadow-sm" : "text-muted hover:text-foreground"
                    }`}
                  >
                    {opt.label}
                  </button>
                ))}
              </div>
            </div>

            {allTags.length > 0 && (
              <Select aria-label="Tag" size="sm" className="w-36" value={tag || "__all"} onValueChange={(v) => setTag(v === "__all" ? "" : v)} options={[{ value: "__all", label: "All tags" }, ...allTags.map((t) => ({ value: t, label: t }))]} />
            )}
            <span className="text-xs text-muted">
              {filtered.length} {filtered.length === 1 ? "item" : "items"}
            </span>
          </div>

          {filtered.length === 0 ? (
            <div className="py-10 text-center text-sm text-muted">
              No jobs or pipelines match your filter.
              <div className="mt-3">
                <Button
                  variant="secondary"
                  size="sm"
                  onClick={() => {
                    setFilterText("");
                    setTypeFilter("all");
                    setStateFilter("all");
                  }}
                >
                  Clear filters
                </Button>
              </div>
            </div>
          ) : (
            <div className="w-full overflow-x-auto">
              <table className="w-full border-collapse text-left text-sm">
                <thead>
                  <tr className="border-b border-border text-xs font-medium text-muted">
                    <th className="py-2 pr-4 font-medium">Name</th>
                    <th className="py-2 pr-4 font-medium">Type</th>
                    <th className="py-2 pr-4 font-medium">Recent runs</th>
                    <th className="py-2 pr-4 font-medium">Trigger</th>
                    <th className="py-2 pr-4 font-medium">Run as</th>
                    <th className="py-2 pr-4 font-medium">Next run</th>
                    <th className="py-2 text-right font-medium" />
                  </tr>
                </thead>
                <tbody className="divide-y divide-border">
                  {filtered.map((row) => {
                    const recentOldestFirst = [...row.recentRuns].reverse();
                    return (
                      <tr
                        key={`${row.kind}-${row.id}`}
                        onClick={() => openRow(row)}
                        className="h-10 cursor-pointer transition-colors hover:bg-card-hover/60"
                      >
                        <td className="py-2 pr-4">
                          <div className="flex items-start gap-2">
                            <button
                              type="button"
                              aria-label={favorites.includes(row.id) ? `Remove ${row.name} from favorites` : `Add ${row.name} to favorites`}
                              aria-pressed={favorites.includes(row.id)}
                              onClick={(e) => {
                                e.stopPropagation();
                                toggleFavorite(row.id);
                              }}
                              className={`mt-0.5 cursor-pointer rounded p-0.5 ${favorites.includes(row.id) ? "text-warning" : "text-muted/50 hover:text-foreground"}`}
                            >
                              <Star className="size-3.5" fill={favorites.includes(row.id) ? "currentColor" : "none"} />
                            </button>
                            <div className="flex min-w-0 flex-col">
                              <span className="flex flex-wrap items-center gap-1.5 font-medium text-foreground">
                                {row.name}
                                {row.tags.map((t) => (
                                  <Badge key={t} tone="neutral">{t}</Badge>
                                ))}
                              </span>
                              <span className="truncate font-mono text-2xs text-muted">{row.path}</span>
                            </div>
                          </div>
                        </td>
                        <td className="py-2 pr-4 whitespace-nowrap">
                          <span className="inline-flex items-center gap-1.5 text-xs text-muted">
                            {row.kind === "job" ? (
                              <FileCode className="size-4" aria-hidden />
                            ) : (
                              <Workflow className="size-4" aria-hidden />
                            )}
                            <span>{row.kind === "job" ? "Job" : "Pipeline"}</span>
                          </span>
                        </td>
                        <td className="py-2 pr-4 whitespace-nowrap">
                          {row.starting ? (
                            <Badge tone="neutral">Starting…</Badge>
                          ) : recentOldestFirst.length > 0 ? (
                            <div className="flex items-center gap-1.5" aria-label="Recent runs">
                              {recentOldestFirst.map((r, idx) => (
                                <span
                                  key={`${r.id ?? "run"}-${idx}`}
                                  title={`${r.state}${r.started_ms ? ` · ${when(r.started_ms)}` : ""}`}
                                  className={`size-3.5 rounded-[3px] ${recentDotColor(r.state)}`}
                                />
                              ))}
                            </div>
                          ) : (
                            <span className="text-xs text-muted">—</span>
                          )}
                        </td>
                        <td className="py-2 pr-4 whitespace-nowrap text-xs text-muted">
                          {row.paused ? `Paused · ${row.scheduleLabel}` : row.scheduleLabel}
                        </td>
                        <td className="py-2 pr-4 whitespace-nowrap">
                          <Principal id={row.owner} />
                        </td>
                        <td className="py-2 pr-4 whitespace-nowrap text-xs text-muted">
                          {row.nextRunLabel}
                        </td>
                        <td className="py-2 text-right whitespace-nowrap" onClick={(e) => e.stopPropagation()}>
                          <div className="inline-flex items-center justify-end gap-1">
                            <Button
                              variant="ghost"
                              size="icon-sm"
                              aria-label={row.starting ? "Starting" : `Run ${row.name} now`}
                              title={row.starting ? "Starting…" : "Run now"}
                              disabled={actionBusyId !== null || row.starting}
                              onClick={() => void handleRunNow(row)}
                            >
                              <Play className="size-4" />
                            </Button>
                            <Menu>
                              <MenuTrigger asChild>
                                <Button
                                  variant="ghost"
                                  size="icon-sm"
                                  aria-label={`Actions for ${row.name}`}
                                  disabled={actionBusyId !== null}
                                >
                                  <MoreHorizontal className="size-4" />
                                </Button>
                              </MenuTrigger>
                              <MenuContent align="end">
                                <MenuItem
                                  disabled={row.starting}
                                  onSelect={() => void handleRunNow(row)}
                                >
                                  <Play className="size-4" /> {row.starting ? "Starting…" : "Run now"}
                                </MenuItem>
                                <MenuItem onSelect={() => void handleTogglePause(row)}>
                                  {row.paused ? (
                                    <>
                                      <Play className="size-4" /> Resume
                                    </>
                                  ) : (
                                    <>
                                      <Pause className="size-4" /> Pause
                                    </>
                                  )}
                                </MenuItem>
                                {!isPipelineRecord(row) && (
                                  <MenuItem className="text-danger" onSelect={() => void handleDeleteLegacyJob(row)}>
                                    <Trash2 className="size-4" /> Delete
                                  </MenuItem>
                                )}
                              </MenuContent>
                            </Menu>
                          </div>
                        </td>
                      </tr>
                    );
                  })}
                </tbody>
              </table>
            </div>
          )}
        </div>
      )}

      {creatingPipeline && (
        <PipelineNewDialog
          ws={ws}
          onClose={() => setCreatingPipeline(false)}
          onCreated={(id) => {
            setCreatingPipeline(false);
            go({ screen: "pipeline", ws, id });
          }}
        />
      )}
      {creatingJob && (
        <OneStepJobDialog
          ws={ws}
          onClose={() => setCreatingJob(false)}
          onCreated={(id) => {
            setCreatingJob(false);
            go({ screen: "pipeline", ws, id });
          }}
        />
      )}
      <IngestWizard
        ws={ws}
        open={ingesting}
        onOpenChange={setIngesting}
        onSuccess={reloadAll}
      />
    </Body>
  );
}

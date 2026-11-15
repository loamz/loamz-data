import { Activity, ArrowLeft, BarChart3, Database, ExternalLink } from "lucide-react";
import { useState } from "react";
import { useLoad } from "@/hooks";
import { Body, Badge, Button, DataTable, DetailBlock, DetailRow, ObjectHeader, Page, PageEmpty, Tabs, TabsContent, TabsList, TabsTrigger, type Column } from "@/design";
import { Principal } from "@/components/Principal";
import { go, hrefOf } from "@/route";
import { getExperiment, metricHistory, resolveCatalogObject, searchRuns, searchTraces, traceArtifact } from "./api";
import { mapMetricHistory, mapRuns, mapSpanTree, mapTraces, type RunEntry, type SpanNode } from "./model";
import { RunFiles } from "./RunFiles";

export function Experiment({ ws, id, tab, traceId }: { ws: string; id: string; tab: "runs" | "traces"; traceId?: string }) {
  const resolved = useLoad(async () => {
    const { item, name } = await resolveCatalogObject(ws, id, "experiment");
    const { experiment } = await getExperiment(ws, name);
    return { item, name, experimentId: experiment.experiment_id };
  }, `${ws}:${id}`);
  const experiment = resolved.data;
  const runs = useLoad(
    async () => (experiment ? { experimentId: experiment.experimentId, items: mapRuns(await searchRuns(ws, experiment.experimentId)) } : null),
    `${ws}:${experiment?.experimentId ?? "waiting-runs"}`,
  );
  const traces = useLoad(
    async () => (experiment ? { experimentId: experiment.experimentId, items: mapTraces(await searchTraces(ws, experiment.experimentId)) } : null),
    `${ws}:${experiment?.experimentId ?? "waiting-traces"}`,
  );

  if (resolved.error && !experiment) {
    return (
      <Page title="Not found" onBack={() => go({ screen: "catalog", ws, id: null })}>
        <PageEmpty icon={Database} title="This experiment isn't here, or you can't see it">{resolved.error.message}</PageEmpty>
      </Page>
    );
  }
  if (!experiment) return <Body><p className="text-sm text-muted">Loading experiment…</p></Body>;

  const changeTab = (next: string) => {
    if (next === "runs" || next === "traces") go({ screen: "mlflow-experiment", ws, id, tab: next });
  };

  return (
    <Body>
      <ObjectHeader
        crumbs={[{ label: "Catalog", onClick: () => go({ screen: "catalog", ws, id: experiment.item.parent_id || null }) }]}
        icon={Activity}
        title={experiment.item.name}
        actions={
          <>
            <Badge tone="neutral">Experiment</Badge>
            <Button variant="secondary" size="sm" onClick={() => go({ screen: "mlflow-view", ws, to: `experiments/${experiment.experimentId}/${tab === "traces" ? "traces" : "runs"}` })}>
              <ExternalLink /> Open in MLflow
            </Button>
          </>
        }
      />
      <Tabs value={tab} onValueChange={changeTab} className="flex min-h-0 flex-1 flex-col">
        <TabsList aria-label="Experiment views">
          <TabsTrigger value="runs"><BarChart3 /> Runs</TabsTrigger>
          <TabsTrigger value="traces"><Activity /> Traces</TabsTrigger>
        </TabsList>
        <TabsContent value="runs" className="min-h-0 flex-1">
          {runs.error ? (
            <p role="alert" className="py-4 text-sm text-danger">{runs.error.message}</p>
          ) : runs.loading && (!runs.data || runs.data.experimentId !== experiment.experimentId) ? (
            <p className="py-4 text-sm text-muted">Loading runs…</p>
          ) : (
            <RunList ws={ws} experimentId={experiment.experimentId} runs={runs.data?.items ?? []} />
          )}
        </TabsContent>
        <TabsContent value="traces" className="min-h-0 flex-1">
          {traceId ? (
            <TraceDetail key={traceId} ws={ws} experimentId={experiment.experimentId} traceId={traceId} back={() => go({ screen: "mlflow-experiment", ws, id, tab: "traces" })} />
          ) : traces.error ? (
            <p role="alert" className="py-4 text-sm text-danger">{traces.error.message}</p>
          ) : traces.loading && (!traces.data || traces.data.experimentId !== experiment.experimentId) ? (
            <p className="py-4 text-sm text-muted">Loading traces…</p>
          ) : (
            <TraceList ws={ws} id={id} traces={traces.data?.items ?? []} />
          )}
        </TabsContent>
      </Tabs>
    </Body>
  );
}

function RunList({ ws, experimentId, runs }: { ws: string; experimentId: string; runs: RunEntry[] }) {
  const columns: Column<RunEntry>[] = [
    { key: "name", header: "Run", width: "fill", cell: (run) => <span className="font-medium">{run.name}</span> },
    { key: "status", header: "Status", cell: (run) => <Badge tone={run.status === "FINISHED" ? "success" : run.status === "FAILED" ? "danger" : "neutral"}>{run.status}</Badge> },
    { key: "started", header: "Started", cell: (run) => run.startedAt ? new Date(run.startedAt).toLocaleString() : "—" },
    { key: "owner", header: "By", cell: (run) => run.userId ? <Principal id={/^(user|group|sp):/.test(run.userId) ? run.userId : `user:${run.userId}`} /> : "—" },
  ];

  return (
    <div className="flex min-h-0 flex-col gap-4 pt-3">
      {runs.length === 0 ? (
        <PageEmpty icon={BarChart3} title="No runs yet">Runs logged to this experiment will appear here.</PageEmpty>
      ) : (
        <RunDetails ws={ws} experimentId={experimentId} runs={runs} columns={columns} />
      )}
    </div>
  );
}

function RunDetails({ ws, experimentId, runs, columns }: { ws: string; experimentId: string; runs: RunEntry[]; columns: Column<RunEntry>[] }) {
  const [selectedId, setSelectedId] = useState(runs[0]?.id ?? "");
  const [compared, setCompared] = useState<string[]>([]);
  const selected = runs.find((run) => run.id === selectedId) ?? runs[0];
  const chartRunIds = compared.length ? compared : selected ? [selected.id] : [];
  const metricNames = [...new Set(runs.flatMap((run) => Object.keys(run.metrics)))].slice(0, 6);
  const historyKey = `${ws}:${chartRunIds.join(",")}:${metricNames.join(",")}`;
  const histories = useLoad(async () => {
    const entries = await Promise.all(chartRunIds.flatMap((runId) =>
      metricNames.map(async (key) => [runId, key, await metricHistory(ws, runId, key)] as const),
    ));
    return Object.fromEntries(entries.map(([runId, key, points]) => [`${runId}:${key}`, mapMetricHistory(points)]));
  }, historyKey);

  const toggleCompared = (runId: string) => {
    setCompared((current) => current.includes(runId)
      ? current.filter((id) => id !== runId)
      : [...current, runId].slice(-2));
  };
  const runColumns: Column<RunEntry>[] = [
    ...columns,
    {
      key: "compare",
      header: "Compare",
      cell: (run) => (
        <Button
          variant={compared.includes(run.id) ? "accent" : "ghost"}
          size="sm"
          aria-pressed={compared.includes(run.id)}
          onClick={(event) => {
            event.stopPropagation();
            toggleCompared(run.id);
          }}
        >
          {compared.includes(run.id) ? "Comparing" : "Compare"}
        </Button>
      ),
    },
  ];

  return (
    <>
      <DataTable columns={runColumns} rows={runs} rowKey={(run) => run.id} selected={selected?.id} onOpen={(run) => setSelectedId(run.id)} count={`${runs.length} ${runs.length === 1 ? "run" : "runs"}`} />
      {compared.length > 0 && (
        <div className="grid gap-3 md:grid-cols-2">
          {compared.map((runId) => {
            const run = runs.find((entry) => entry.id === runId);
            return run ? <RunSummary key={run.id} run={run} /> : null;
          })}
        </div>
      )}
      <div className="grid gap-5 xl:grid-cols-[minmax(0,1.3fr)_minmax(18rem,1fr)]">
        <div className="flex min-w-0 flex-col gap-5">
          <MetricCharts key={historyKey} runs={chartRunIds.map((id) => runs.find((run) => run.id === id)).filter((run): run is RunEntry => Boolean(run))} metricNames={metricNames} histories={histories.loading ? {} : histories.data ?? {}} loading={histories.loading} error={histories.error?.message} />
          {selected && <RunFiles key={selected.id} ws={ws} experimentId={experimentId} runId={selected.id} />}
        </div>
        {compared.length === 0 && selected ? <RunSummary run={selected} /> : null}
      </div>
    </>
  );
}

function RunSummary({ run }: { run: RunEntry }) {
  return (
    <DetailBlock title={run.name}>
      <DetailRow label="Status"><Badge tone={run.status === "FAILED" ? "danger" : run.status === "FINISHED" ? "success" : "neutral"}>{run.status}</Badge></DetailRow>
      <DetailRow label="Started">{run.startedAt ? new Date(run.startedAt).toLocaleString() : "—"}</DetailRow>
      <KeyValues title="Parameters" values={run.params} />
      <KeyValues title="Metrics" values={Object.fromEntries(Object.entries(run.metrics).map(([key, value]) => [key, String(value)]))} />
      <KeyValues title="Tags" values={run.tags} />
    </DetailBlock>
  );
}

function KeyValues({ title, values }: { title: string; values: Record<string, string> }) {
  const entries = Object.entries(values);
  return (
    <div className="mt-2">
      <h3 className="mb-1 text-xs font-semibold text-muted">{title}</h3>
      {entries.length === 0 ? <p className="text-xs text-muted">None</p> : (
        <dl className="flex flex-col gap-1">
          {entries.map(([key, value]) => <div key={key} className="grid grid-cols-[minmax(0,1fr)_minmax(0,1.4fr)] gap-2 text-xs"><dt className="truncate text-muted">{key}</dt><dd className="break-all font-mono">{value}</dd></div>)}
        </dl>
      )}
    </div>
  );
}

function MetricCharts({ runs, metricNames, histories, loading, error }: { runs: RunEntry[]; metricNames: string[]; histories: Record<string, { step: number; value: number; timestamp: number }[]>; loading: boolean; error?: string }) {
  if (metricNames.length === 0) return <p className="text-sm text-muted">No metrics were logged.</p>;
  return (
    <section className="flex flex-col gap-3">
      <h2 className="text-sm font-semibold">Metric history</h2>
      {loading && <p className="text-xs text-muted">Loading metric history…</p>}
      {error && <p role="alert" className="text-xs text-danger">{error}</p>}
      <div className="grid gap-3 md:grid-cols-2">
        {metricNames.map((name) => {
          const series = runs.map((run) => ({ run, points: histories[`${run.id}:${name}`] ?? [] })).filter((line) => line.points.length > 0);
          const all = series.flatMap((line) => line.points);
          const min = Math.min(...all.map((point) => point.value));
          const max = Math.max(...all.map((point) => point.value));
          const range = max - min || 1;
          return (
            <div key={name} className="rounded-lg border border-border bg-background/40 p-3">
              <h3 className="truncate text-xs font-semibold" title={name}>{name}</h3>
              {series.length === 0 ? <p className="mt-3 text-xs text-muted">No history for this metric.</p> : (
                <>
                  <svg viewBox="0 0 100 48" role="img" aria-label={`${name} metric history`} className="mt-2 h-32 w-full overflow-visible">
                    <line x1="0" x2="100" y1="47" y2="47" className="stroke-border" />
                    {series.map(({ run, points }, index) => {
                      const coordinates = points.map((point, i) => {
                        const x = points.length === 1 ? 50 : i / (points.length - 1) * 100;
                        const y = 46 - (point.value - min) / range * 42;
                        return `${x},${y}`;
                      }).join(" ");
                      return <polyline key={run.id} points={coordinates} fill="none" strokeWidth="1.5" vectorEffect="non-scaling-stroke" className={index === 0 ? "stroke-accent" : "stroke-accent-2"} />;
                    })}
                  </svg>
                  <ul className="flex flex-wrap gap-x-3 gap-y-1 text-2xs text-muted">
                    {series.map(({ run }, index) => <li key={run.id} className={index === 0 ? "text-accent" : "text-accent-2"}>{run.name}</li>)}
                  </ul>
                </>
              )}
            </div>
          );
        })}
      </div>
    </section>
  );
}

function TraceList({ ws, id, traces }: { ws: string; id: string; traces: { id: string }[] }) {
  return (
    <div className="flex flex-col gap-3 pt-3">
      <p className="text-xs text-muted">Latest 100 traces. Traces are private to the person who made them.</p>
      {traces.length === 0 ? (
        <PageEmpty icon={Activity} title="No traces to show">There may be no traces yet, or you may not have access to another person's traces.</PageEmpty>
      ) : (
        <ul className="divide-y divide-border rounded-lg border border-border">
          {traces.map((trace) => (
            <li key={trace.id} className="px-3 py-2">
              <a className="font-mono text-sm text-accent hover:underline" href={hrefOf({ screen: "mlflow-experiment", ws, id, tab: "traces", traceId: trace.id })}>{trace.id}</a>
            </li>
          ))}
        </ul>
      )}
    </div>
  );
}

function TraceDetail({ ws, experimentId, traceId, back }: { ws: string; experimentId: string; traceId: string; back: () => void }) {
  const result = useLoad(() => traceArtifact(ws, experimentId, traceId), `${ws}:${experimentId}:${traceId}`);
  const tree = mapSpanTree(result.data);

  return (
    <div className="flex flex-col gap-3 pt-3">
      <div className="flex items-center gap-2">
        <Button variant="ghost" size="sm" onClick={back}><ArrowLeft /> Traces</Button>
        <h2 className="truncate font-mono text-sm">{traceId}</h2>
      </div>
      {result.error ? <p role="alert" className="text-sm text-danger">{result.error.message}</p> : result.loading && !result.data ? (
        <p className="text-sm text-muted">Loading trace…</p>
      ) : tree.length === 0 ? <PageEmpty icon={Activity} title="No span details available" /> : (
        <ul className="flex flex-col gap-2">
          {tree.map((span) => <Span key={span.id} span={span} depth={0} />)}
        </ul>
      )}
    </div>
  );
}

function Span({ span, depth }: { span: SpanNode; depth: number }) {
  const content = (value: unknown) => typeof value === "string" ? value : JSON.stringify(value, null, 2);
  return (
    <li className="min-w-0">
      <div className="rounded-lg border border-border bg-background/40 p-3" style={{ marginInlineStart: `${Math.min(depth, 8) * 1.25}rem` }}>
        <div className="flex items-center gap-2">
          <h3 className="min-w-0 flex-1 truncate text-sm font-medium">{span.name}</h3>
          {span.status && <Badge tone={span.status === "ERROR" ? "danger" : "neutral"}>{span.status}</Badge>}
        </div>
        {span.contentKept ? (
          <div className="mt-2 grid gap-2 md:grid-cols-2">
            {span.inputs !== undefined && span.inputs !== null && <pre className="overflow-auto rounded bg-card p-2 text-xs"><span className="block text-muted">Inputs</span>{content(span.inputs)}</pre>}
            {span.outputs !== undefined && span.outputs !== null && <pre className="overflow-auto rounded bg-card p-2 text-xs"><span className="block text-muted">Outputs</span>{content(span.outputs)}</pre>}
          </div>
        ) : <p className="mt-2 text-xs text-muted">Content not kept</p>}
      </div>
      {span.children.length > 0 && (
        <ul className="mt-2 flex flex-col gap-2">
          {span.children.map((child) => <Span key={child.id} span={child} depth={depth + 1} />)}
        </ul>
      )}
    </li>
  );
}

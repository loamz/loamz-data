import { MoreHorizontal, RefreshCw, Sigma, Trash2 } from "lucide-react";
import { useEffect, useState } from "react";
import * as api from "@/api";
import { AccessList } from "@/components/AccessList";
import { Principal } from "@/components/Principal";
import { Body, Button, DataTable, DetailBlock, DetailRow, Menu, MenuContent, MenuItem, MenuTrigger, ObjectHeader, PageEmpty, Tabs, TabsContent, TabsList, TabsTrigger, WithRail, confirmAction, toast, type Column } from "@/design";
import { when } from "@/format";
import { useLoad } from "@/hooks";
import { go } from "@/route";
import { Preview } from "./Preview";

const busyStates = ["queued", "running"];

export function FeatureDetail({ ws, id }: { ws: string; id: string }) {
  const loaded = useLoad(() => api.featureGet(ws, id), `${ws}/${id}`);
  const runs = useLoad(() => api.featureRuns(ws, id), `${ws}/${id}/runs`);
  const [tab, setTab] = useState("schema");
  const [busy, setBusy] = useState(false);
  const view = loaded.data;
  const reload = loaded.reload;
  const reloadRuns = runs.reload;

  // While a job is under way the page looks again, until it ends.
  const working = (runs.data ?? []).some((r) => busyStates.includes(r.state));
  useEffect(() => {
    if (!working) return;
    const t = setInterval(() => {
      reloadRuns();
      reload();
    }, 3000);
    return () => clearInterval(t);
  }, [working, reload, reloadRuns]);

  const back = () => go({ screen: "features", ws, id: null });
  if (!view) {
    return (
      <Body>
        <ObjectHeader icon={Sigma} title="Features" crumbs={[{ label: "Features", onClick: back }]} />
        {loaded.error ? (
          <PageEmpty icon={Sigma} title={loaded.error.status === 404 ? "This feature view is not available" : "Could not load this feature view"}>
            {loaded.error.status === 404 ? "It was deleted, or you cannot see it." : loaded.error.message}
          </PageEmpty>
        ) : (
          <p className="text-sm text-muted">Loading…</p>
        )}
      </Body>
    );
  }
  const def = view.definition;

  async function materialize() {
    setBusy(true);
    try {
      await api.materializeFeature(ws, id);
      toast.success("Materialization queued");
      setTab("history");
    } catch (e) {
      toast.error("Could not materialize", (e as Error).message);
    } finally {
      setBusy(false);
      reloadRuns();
    }
  }
  async function remove() {
    if (!(await confirmAction({ title: `Drop ${view?.name}?`, description: "The view and its online values are removed. The source table stays as it is.", confirmLabel: "Drop", danger: true }))) return;
    try {
      await api.drop(ws, id);
      toast.success(`Dropping ${view?.name}`);
      back();
    } catch (e) {
      toast.error("Could not drop it", (e as Error).message);
    }
  }

  const store = view.store;
  const rail = (
    <>
      <DetailBlock title="About this feature view">
        <DetailRow label="Owner"><Principal id={view.owner} /></DetailRow>
        <DetailRow label="Time to live">{def.ttl_hours ? `${def.ttl_hours} h` : "No limit"}</DetailRow>
        <DetailRow label="Online">{view.online ? "Yes" : "No"}</DetailRow>
        <DetailRow label="Materialized">{view.last_materialized_ms ? when(view.last_materialized_ms) : "never"}</DetailRow>
      </DetailBlock>
      {view.online && (
        <DetailBlock title="Online store">
          {def.connection && <DetailRow label="Connection">{def.connection}</DetailRow>}
          {store.state === "unreachable" && <p role="alert" className="text-danger">The store cannot be reached.</p>}
          {store.state === "ready" && <DetailRow label="Entities">{(store.entities ?? 0).toLocaleString()}</DetailRow>}
          {store.state === "ready" && <DetailRow label="Last written">{store.written_ms ? when(store.written_ms) : "never"}</DetailRow>}
        </DetailBlock>
      )}
    </>
  );

  const schema = [
    ...def.entities.map((e) => ({ name: e.key, type: e.type, role: `Key of ${e.name}`, description: "" })),
    { name: def.timestamp, type: "timestamp", role: "Timestamp", description: "" },
    ...def.features.map((f) => ({ name: f.name, type: f.type, role: "Feature", description: f.description })),
  ];
  const schemaColumns: Column<(typeof schema)[number]>[] = [
    { key: "name", header: "Column", cell: (c) => <span className="font-medium">{c.name}</span> },
    { key: "type", header: "Type", cell: (c) => <span className="font-mono text-xs">{c.type}</span> },
    { key: "role", header: "Role", cell: (c) => c.role },
    { key: "description", header: "Description", width: "fill", cell: (c) => c.description },
  ];
  const runColumns: Column<api.FeatureRun>[] = [
    { key: "op", header: "Job", cell: (r) => (r.op === "materialize" ? "Materialize" : "Point-in-time join") },
    { key: "state", header: "State", cell: (r) => <span className={r.state === "failed" || r.state === "timed_out" ? "text-danger" : undefined}>{r.state.replace("_", " ")}</span> },
    { key: "rows", header: "Rows", align: "right", cell: (r) => (r.rows === null ? <span className="text-muted">-</span> : r.rows.toLocaleString()) },
    { key: "by", header: "By", cell: (r) => <Principal id={`user:${r.requested_by}`} /> },
    { key: "when", header: "Started", width: "fill", cell: (r) => when(r.created_ms) },
  ];

  return (
    <Body>
      <ObjectHeader
        crumbs={[{ label: "Features", onClick: back }]}
        icon={Sigma}
        title={view.name}
        actions={
          view.can_modify ? (
            <>
              {view.online && (
                <Button variant="primary" disabled={busy || working} onClick={() => void materialize()}>
                  <RefreshCw /> Materialize
                </Button>
              )}
              <Menu>
                <MenuTrigger asChild>
                  <Button variant="ghost" size="icon" aria-label="More">
                    <MoreHorizontal />
                  </Button>
                </MenuTrigger>
                <MenuContent align="end">
                  <MenuItem className="text-danger" onSelect={() => void remove()}>
                    <Trash2 /> Drop…
                  </MenuItem>
                </MenuContent>
              </Menu>
            </>
          ) : undefined
        }
      />
      <Tabs value={tab} onValueChange={setTab} className="flex flex-col gap-3">
        <TabsList variant="line">
          <TabsTrigger value="schema">Schema</TabsTrigger>
          <TabsTrigger value="source">Source</TabsTrigger>
          <TabsTrigger value="history">Materialization history</TabsTrigger>
          <TabsTrigger value="preview">Preview</TabsTrigger>
          <TabsTrigger value="access">Access</TabsTrigger>
        </TabsList>
        <TabsContent value="schema">
          <WithRail rail={rail}>
            <DataTable columns={schemaColumns} rows={schema} rowKey={(c) => c.name} empty="No columns." />
          </WithRail>
        </TabsContent>
        <TabsContent value="source">
          <div className="flex max-w-xl flex-col gap-2 text-sm">
            <DetailRow label="Table">{def.source}</DetailRow>
            <DetailRow label="Timestamp column">{def.timestamp}</DetailRow>
            <DetailRow label="Entity keys">{def.entities.map((e) => `${e.key} (${e.type})`).join(", ")}</DetailRow>
          </div>
        </TabsContent>
        <TabsContent value="history">
          {runs.error ? (
            <p role="alert" className="text-sm text-danger">{runs.error.message}</p>
          ) : (
            <DataTable columns={runColumns} rows={runs.data ?? []} rowKey={(r) => r.run_id} onOpen={(r) => go({ screen: "run", ws, id: r.run_id })} empty="No job has used this view yet." />
          )}
        </TabsContent>
        <TabsContent value="preview">
          <Preview ws={ws} view={view} />
        </TabsContent>
        <TabsContent value="access">
          <div className="flex flex-col gap-3">
            <p className="max-w-2xl text-sm text-muted">Reader can see the view and read its values (SELECT). Contributor can also change and materialize it (MODIFY). Owner can also manage access (MANAGE).</p>
            <AccessList ws={ws} id={id} kind="feature_view" parent={view.parent_id} />
          </div>
        </TabsContent>
      </Tabs>
    </Body>
  );
}

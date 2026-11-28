import { Plus, Sigma } from "lucide-react";
import { useState } from "react";
import * as api from "@/api";
import { Body, Button, DataTable, ObjectHeader, PageEmpty, type Column } from "@/design";
import { when } from "@/format";
import { useLoad } from "@/hooks";
import { go } from "@/route";
import { FeatureDialog } from "./FeatureDialog";

export function FeatureList({ ws }: { ws: string }) {
  const loaded = useLoad(() => api.featureList(ws), ws);
  const [filter, setFilter] = useState("");
  const [making, setMaking] = useState(false);
  const items = loaded.data ?? [];
  const columns: Column<api.FeatureView>[] = [
    { key: "name", header: "Name", width: "fill", cell: (v) => <span className="font-medium">{v.name}</span> },
    { key: "source", header: "Source", cell: (v) => v.definition.source },
    { key: "keys", header: "Keys", cell: (v) => v.definition.entities.map((e) => e.key).join(", ") },
    { key: "features", header: "Features", align: "right", cell: (v) => v.definition.features.length },
    { key: "online", header: "Online", cell: (v) => (v.online ? "Yes" : <span className="text-muted">No</span>) },
    { key: "last", header: "Materialized", cell: (v) => (v.last_materialized_ms ? when(v.last_materialized_ms) : <span className="text-muted">never</span>) },
  ];
  const matching = items.filter((v) => v.name.toLowerCase().includes(filter.trim().toLowerCase()));
  const create = (
    <Button variant="primary" onClick={() => setMaking(true)}>
      <Plus /> Create feature view
    </Button>
  );
  return (
    <Body>
      <ObjectHeader icon={Sigma} title="Features" actions={items.length > 0 || loaded.error ? create : undefined} />
      {loaded.error && !loaded.data ? (
        <p role="alert" className="text-sm text-danger">{loaded.error.message}</p>
      ) : loaded.loading && !loaded.data ? (
        <p className="text-sm text-muted">Loading…</p>
      ) : items.length === 0 ? (
        <PageEmpty icon={Sigma} title="No feature views yet" action={create}>
          A feature view names columns of a table that models learn from and are served with.
        </PageEmpty>
      ) : (
        <DataTable
          columns={columns}
          rows={matching}
          rowKey={(v) => v.id}
          onOpen={(v) => go({ screen: "features", ws, id: v.id })}
          filter={filter}
          onFilter={setFilter}
          count={`${matching.length} ${matching.length === 1 ? "view" : "views"}`}
          empty="No matching feature views."
        />
      )}
      <FeatureDialog ws={ws} open={making} onOpenChange={setMaking} onDone={(created) => go({ screen: "features", ws, id: created })} />
    </Body>
  );
}

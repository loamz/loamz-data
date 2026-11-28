import { Cpu, Plus } from "lucide-react";
import { useEffect, useState } from "react";
import * as api from "@/api";
import { Body, Button, DataTable, ObjectHeader, PageEmpty, type Column } from "@/design";
import { useLoad } from "@/hooks";
import { go } from "@/route";
import { when } from "@/format";
import { EndpointDialog } from "./EndpointDialog";
import { pinLabel } from "./definition";
import { StateDot, latency, stateLabel } from "./state";

export function ServingList({ ws }: { ws: string }) {
  const loaded = useLoad(async () => (await api.servingList(ws)).items, ws);
  const { reload } = loaded;
  const [filter, setFilter] = useState("");
  const [making, setMaking] = useState(false);
  const items = loaded.data ?? [];
  const starting = items.some((e) => e.state === "starting");
  useEffect(() => {
    const t = setInterval(reload, starting ? 5000 : 30_000);
    return () => clearInterval(t);
  }, [starting, reload]);

  const columns: Column<api.ServingEndpoint>[] = [
    { key: "state", header: "State", cell: (e) => <span className="inline-flex items-center gap-2"><StateDot state={e.state} />{stateLabel[e.state]}</span> },
    { key: "name", header: "Name", width: "fill", cell: (e) => <span className="font-medium">{e.name}</span> },
    { key: "model", header: "Model", cell: (e) => <span>{e.model} <span className="text-muted">{pinLabel(e.definition)}</span></span> },
    { key: "compute", header: "Compute", cell: (e) => e.compute ?? <span className="text-muted">Any</span> },
    { key: "requests", header: "Requests, 24 h", align: "right", cell: (e) => e.requests_24h.toLocaleString() },
    { key: "errors", header: "Errors, 24 h", align: "right", cell: (e) => <span className={e.errors_24h > 0 ? "text-danger" : undefined}>{e.errors_24h.toLocaleString()}</span> },
    { key: "p95", header: "p95", align: "right", cell: (e) => latency(e.p95_ms) },
    { key: "last", header: "Last request", cell: (e) => (e.last_request_ms ? when(e.last_request_ms) : <span className="text-muted">never</span>) },
  ];
  const matching = items.filter((e) => e.name.toLowerCase().includes(filter.trim().toLowerCase()));
  const create = (
    <Button variant="primary" onClick={() => setMaking(true)}>
      <Plus /> Create endpoint
    </Button>
  );
  return (
    <Body>
      <ObjectHeader icon={Cpu} title="Serving" actions={items.length > 0 || loaded.error ? create : undefined} />
      {loaded.error && !loaded.data ? (
        <p role="alert" className="text-sm text-danger">{loaded.error.message}</p>
      ) : loaded.loading && !loaded.data ? (
        <p className="text-sm text-muted">Loading…</p>
      ) : items.length === 0 ? (
        <PageEmpty icon={Cpu} title="No endpoints yet" action={create}>
          An endpoint serves a registered model over HTTPS.
        </PageEmpty>
      ) : (
        <DataTable
          columns={columns}
          rows={matching}
          rowKey={(e) => e.id}
          onOpen={(e) => go({ screen: "serving", ws, id: e.id })}
          filter={filter}
          onFilter={setFilter}
          count={`${matching.length} ${matching.length === 1 ? "endpoint" : "endpoints"}`}
          empty="No matching endpoints."
        />
      )}
      <EndpointDialog ws={ws} open={making} onOpenChange={setMaking} onDone={(created) => (created ? go({ screen: "serving", ws, id: created }) : reload())} />
    </Body>
  );
}

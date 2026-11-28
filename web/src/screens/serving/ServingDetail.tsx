import { Cpu, MoreHorizontal, Pencil, Play, Square, Trash2 } from "lucide-react";
import { useEffect, useState } from "react";
import * as api from "@/api";
import { AccessList } from "@/components/AccessList";
import { Body, Button, DetailBlock, DetailRow, Menu, MenuContent, MenuItem, MenuTrigger, ObjectHeader, PageEmpty, Tabs, TabsContent, TabsList, TabsTrigger, WithRail, confirmAction, toast } from "@/design";
import { when } from "@/format";
import { useLoad } from "@/hooks";
import { go } from "@/route";
import { EndpointDialog } from "./EndpointDialog";
import { Logs } from "./Logs";
import { TryIt } from "./TryIt";
import { StateDot, latency, stateLabel, stateNote } from "./state";

export function ServingDetail({ ws, id, me }: { ws: string; id: string; me: api.Me | undefined }) {
  const loaded = useLoad(async () => {
    const [endpoint, entry] = await Promise.all([api.servingGet(ws, id), api.get(ws, id).catch(() => null)]);
    return { endpoint, owner: entry?.owner ?? "" };
  }, `${ws}/${id}`);
  const { reload } = loaded;
  const endpoint = loaded.data?.endpoint;
  const [busy, setBusy] = useState(false);
  const [editing, setEditing] = useState(false);
  const [tab, setTab] = useState("overview");

  // While it is starting the page looks again every five seconds, until a runner says it is ready or it stops.
  const starting = endpoint?.state === "starting";
  useEffect(() => {
    if (!starting) return;
    const t = setInterval(reload, 5000);
    return () => clearInterval(t);
  }, [starting, reload]);

  const back = () => go({ screen: "serving", ws, id: null });
  if (loaded.error && !endpoint) {
    return (
      <Body>
        <ObjectHeader icon={Cpu} title="Serving" crumbs={[{ label: "Serving", onClick: back }]} />
        <PageEmpty icon={Cpu} title={loaded.error.status === 404 ? "This endpoint is not available" : "Could not load this endpoint"}>
          {loaded.error.status === 404 ? "It was deleted, or you cannot see it." : loaded.error.message}
        </PageEmpty>
      </Body>
    );
  }
  if (!endpoint) {
    return (
      <Body>
        <ObjectHeader icon={Cpu} title="Serving" crumbs={[{ label: "Serving", onClick: back }]} />
        <p className="text-sm text-muted">Loading…</p>
      </Body>
    );
  }

  const owner = loaded.data?.owner === `user:${me?.subject}` || loaded.data?.owner === me?.subject;
  const admin = me?.workspaces.find((w) => w.id === ws)?.admin === true;
  const canModify = owner || admin;
  const def = endpoint.definition;

  async function power(start: boolean) {
    setBusy(true);
    try {
      await api.servingPower(ws, id, start);
      toast.success(start ? "Starting" : "Stopping");
    } catch (e) {
      toast.error(start ? "Could not start it" : "Could not stop it", (e as Error).message);
    } finally {
      setBusy(false);
      reload();
    }
  }
  async function remove() {
    if (!(await confirmAction({ title: `Drop ${endpoint?.name}?`, description: "The endpoint is deleted now and stops serving. The model stays where it is.", confirmLabel: "Drop", danger: true }))) return;
    try {
      await api.drop(ws, id);
      toast.success(`Dropping ${endpoint?.name}`);
      back();
    } catch (e) {
      toast.error("Could not drop it", (e as Error).message);
    }
  }

  const rail = (
    <>
      <DetailBlock title="Definition">
        <DetailRow label="Model">{def.model}</DetailRow>
        <DetailRow label={def.alias != null ? "Alias" : "Version"}>{def.alias ?? def.version}</DetailRow>
        <DetailRow label="Compute">{def.compute ?? "Any"}</DetailRow>
        <DetailRow label="Memory">{`${def.memory_mb / 1024} GB`}</DetailRow>
        <DetailRow label="CPUs">{def.cpu_millis / 1000}</DetailRow>
        <DetailRow label="Idle stop">{`${def.idle_minutes} min`}</DetailRow>
        <DetailRow label="Minimum">{def.min_instances}</DetailRow>
        <DetailRow label="Secrets">{Object.values(def.env).length ? Object.keys(def.env).join(", ") : "None"}</DetailRow>
      </DetailBlock>
    </>
  );

  return (
    <Body>
      <ObjectHeader
        crumbs={[{ label: "Serving", onClick: back }]}
        icon={Cpu}
        title={endpoint.name}
        actions={
          <>
            {canModify && (endpoint.state === "stopped" || endpoint.state === "failed") && (
              <Button variant="primary" disabled={busy} onClick={() => void power(true)}>
                <Play /> {endpoint.state === "failed" ? "Start again" : "Start"}
              </Button>
            )}
            {canModify && endpoint.state !== "stopped" && (
              <Button variant="secondary" disabled={busy} onClick={() => void power(false)}>
                <Square /> Stop
              </Button>
            )}
            {canModify && (endpoint.state === "stopped" || endpoint.state === "failed") && (
              <Button variant="secondary" onClick={() => setEditing(true)}>
                <Pencil /> Edit
              </Button>
            )}
            {(owner || admin) && (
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
            )}
          </>
        }
      />
      <Tabs value={tab} onValueChange={setTab} className="flex flex-col gap-3">
        <TabsList variant="line">
          <TabsTrigger value="overview">Overview</TabsTrigger>
          <TabsTrigger value="try">Try it</TabsTrigger>
          <TabsTrigger value="logs">Logs</TabsTrigger>
          <TabsTrigger value="access">Access</TabsTrigger>
        </TabsList>
        <TabsContent value="overview">
          <WithRail rail={rail}>
            <div className="flex max-w-xl flex-col gap-5">
              <DetailBlock title="Status">
                <p className="flex items-center gap-2">
                  <StateDot state={endpoint.state} />
                  <span className="font-medium">{stateLabel[endpoint.state]}</span>
                </p>
                <p className="text-muted">{stateNote[endpoint.state]}</p>
                {endpoint.error && <p role="alert" className="text-danger">{endpoint.error}</p>}
                <DetailRow label="Replicas">{endpoint.replicas}</DetailRow>
                <DetailRow label="Last request">{endpoint.last_request_ms ? when(endpoint.last_request_ms) : "never"}</DetailRow>
              </DetailBlock>
              <DetailBlock title="Last 24 hours">
                <DetailRow label="Requests">{endpoint.requests_24h.toLocaleString()}</DetailRow>
                <DetailRow label="Errors">{endpoint.errors_24h.toLocaleString()}</DetailRow>
                <DetailRow label="p50">{latency(endpoint.p50_ms)}</DetailRow>
                <DetailRow label="p95">{latency(endpoint.p95_ms)}</DetailRow>
              </DetailBlock>
            </div>
          </WithRail>
        </TabsContent>
        <TabsContent value="try">
          <TryIt ws={ws} id={id} state={endpoint.state} signature={endpoint.signature} onSent={reload} />
        </TabsContent>
        <TabsContent value="logs">
          <Logs ws={ws} id={id} />
        </TabsContent>
        <TabsContent value="access">
          <div className="flex flex-col gap-3">
            <p className="max-w-2xl text-sm text-muted">Reader can see the endpoint and send requests (EXECUTE). Contributor can also start, stop and change it (MODIFY). Owner can also manage access (MANAGE).</p>
            <AccessList ws={ws} id={id} parent={endpoint.parent_id} />
          </div>
        </TabsContent>
      </Tabs>
      <EndpointDialog ws={ws} open={editing} onOpenChange={setEditing} onDone={reload} edit={{ id, definition: def, owner }} />
    </Body>
  );
}

import { Cpu, KeyRound, MoreHorizontal, Plus, Search, Server, TerminalSquare, Trash2, Zap } from "lucide-react";
import { useEffect, useState } from "react";
import { Badge, Body, Button, Dialog, DialogContent, Input, Menu, MenuContent, MenuItem, MenuTrigger, ObjectHeader, PageEmpty, confirmAction, toast } from "@/design";
import * as api from "@/api";
import { AgentCommand } from "@/components/AgentCommand";
import { CreateCompute } from "@/components/CreateCompute";
import { StateDot } from "@/components/StateDot";
import { PowerButton } from "@/components/PowerButton";
import { computeState, sizeLabel, stateLabel, type ComputeState } from "@/computeState";
import { go } from "@/route";
import { when } from "@/format";
import { useLoad } from "@/hooks";

/**
 * The compute work runs on, in one list. What differs is where it runs, not what it is for: a serverless one runs SQL, starts when you start it and
 * stops a minute after its last statement; a machine of your own is on while its agent is connected and runs SQL and Python jobs in a gVisor sandbox.
 */
export function Compute({ ws, me }: { ws: string; me: api.Me | undefined }) {
  const info = me?.workspaces.find((w) => w.id === ws);
  const [making, setMaking] = useState(false);
  const [shown, setShown] = useState<api.Compute | null>(null);
  const [filter, setFilter] = useState("");
  const [kindTab, setKindTab] = useState<"all" | "serverless" | "agent">("all");
  const [viewMode, setViewMode] = useState<"cards" | "table">("table");
  const [now, setNow] = useState(() => Date.now());
  const targets = useLoad(() => api.computeTargets(ws), ws);
  const { reload } = targets;
  const all = targets.data ?? [];
  // A warehouse notices it has gone idle, and a starting one is watched until it is up.
  const busy = all.some((c) => c.starting);
  useEffect(() => {
    const t = setInterval(() => {
      setNow(Date.now());
      if (busy) reload();
    }, busy ? 2000 : 5000);
    return () => clearInterval(t);
  }, [busy, reload]);

  const serverlessCount = all.filter((c) => c.kind === "serverless").length;
  const machineCount = all.filter((c) => c.kind === "agent").length;
  const matching = all.filter((c) => {
    if (kindTab !== "all" && c.kind !== kindTab) return false;
    return c.name.toLowerCase().includes(filter.trim().toLowerCase());
  });
  const emptyText =
    targets.error?.message ??
    (filter
      ? "No matching compute."
      : kindTab === "serverless"
        ? "No serverless compute yet. Serverless runs SQL on demand and stops when idle."
        : kindTab === "agent"
          ? "No connected machines yet. Attach a machine to run SQL and Python jobs in a gVisor sandbox."
          : "No compute yet. A serverless one runs SQL when you start it; a machine you attach also runs Python jobs in a gVisor sandbox.");

  const renderActions = (c: api.Compute) => (
    <span className="flex items-center justify-end gap-1" onClick={(e) => e.stopPropagation()}>
      {info?.admin && c.kind === "serverless" && <PowerButton ws={ws} compute={c} state={computeState(c, now)} onChanged={reload} />}
      <Button variant="secondary" size="sm" onClick={() => go({ screen: "dashboards", ws, to: "sqllab/" })}>
        <TerminalSquare className="size-4" /> Query
      </Button>
      {info?.admin && (
        <Menu>
          <MenuTrigger asChild>
            <Button variant="ghost" size="icon-sm" aria-label={`More for ${c.name}`}>
              <MoreHorizontal className="size-4" />
            </Button>
          </MenuTrigger>
          <MenuContent align="end">
            {c.kind === "agent" && (
              <MenuItem
                onSelect={async () => {
                  if (!(await confirmAction({ title: `Give ${c.name} a new secret?`, description: "The agent using the old one is turned away until it is given the new one.", confirmLabel: "New secret" }))) return;
                  try {
                    setShown(await api.newComputeSecret(ws, c.id));
                    reload();
                  } catch (e) {
                    toast.error("Could not make a new secret", (e as Error).message);
                  }
                }}
              >
                <KeyRound className="size-4" /> New secret…
              </MenuItem>
            )}
            <MenuItem
              className="text-danger"
              onSelect={async () => {
                if (!(await confirmAction({ title: `Delete ${c.name}?`, description: "What is waiting or running on it fails.", confirmLabel: "Delete", danger: true }))) return;
                try {
                  await api.detachCompute(ws, c.id);
                  reload();
                } catch (e) {
                  toast.error("Could not delete it", (e as Error).message);
                }
              }}
            >
              <Trash2 className="size-4" /> Delete…
            </MenuItem>
          </MenuContent>
        </Menu>
      )}
    </span>
  );

  return (
    <Body>
      <ObjectHeader
        icon={Cpu}
        title="Compute"
        actions={
          info?.admin && (
            <Button variant="primary" onClick={() => setMaking(true)}>
              <Plus className="size-4" /> Create compute
            </Button>
          )
        }
      />

      <div className="flex items-center gap-5 border-b border-border text-sm">
        {(
          [
            { id: "all", label: `All (${all.length})` },
            { id: "serverless", label: `Serverless (${serverlessCount})` },
            { id: "agent", label: `Machines (${machineCount})` },
          ] as const
        ).map((tab) => {
          const active = kindTab === tab.id;
          return (
            <button
              key={tab.id}
              type="button"
              onClick={() => setKindTab(tab.id)}
              className={`-mb-px cursor-pointer border-b-2 pb-2 text-xs font-medium transition-colors ${
                active
                  ? "border-foreground text-foreground"
                  : "border-transparent text-muted hover:text-foreground"
              }`}
            >
              {tab.label}
            </button>
          );
        })}
      </div>

      <div className="flex flex-wrap items-center justify-between gap-2">
        <div className="relative min-w-[12rem] max-w-xs flex-1">
          <Search className="pointer-events-none absolute left-2.5 top-1/2 size-4 -translate-y-1/2 text-muted" aria-hidden />
          <Input
            aria-label="Filter compute"
            placeholder="Filter compute…"
            className="pl-9"
            value={filter}
            onChange={(e) => setFilter(e.target.value)}
          />
        </div>
        <div className="inline-flex items-center rounded-lg border border-border bg-background p-0.5 text-xs">
          <button
            type="button"
            onClick={() => setViewMode("table")}
            className={`cursor-pointer rounded-md px-2.5 py-1 font-medium transition-colors ${
              viewMode === "table" ? "bg-card text-foreground shadow-sm" : "text-muted hover:text-foreground"
            }`}
          >
            Table
          </button>
          <button
            type="button"
            onClick={() => setViewMode("cards")}
            className={`cursor-pointer rounded-md px-2.5 py-1 font-medium transition-colors ${
              viewMode === "cards" ? "bg-card text-foreground shadow-sm" : "text-muted hover:text-foreground"
            }`}
          >
            Cards
          </button>
        </div>
      </div>

      {matching.length === 0 ? (
        <PageEmpty
          icon={Cpu}
          title={kindTab === "serverless" ? "No serverless compute" : kindTab === "agent" ? "No connected machines" : "No compute resources"}
          action={
            info?.admin && (
              <Button variant="primary" onClick={() => setMaking(true)}>
                <Plus className="size-4" /> Create compute
              </Button>
            )
          }
        >
          {emptyText}
        </PageEmpty>
      ) : viewMode === "table" ? (
        <div className="w-full overflow-x-auto">
          <table className="w-full border-collapse text-left text-sm">
            <thead>
              <tr className="border-b border-border text-xs font-medium text-muted">
                <th className="py-2.5 pr-4 font-medium">State</th>
                <th className="py-2.5 pr-4 font-medium">Name</th>
                <th className="py-2.5 pr-4 font-medium">Type</th>
                <th className="py-2.5 pr-4 font-medium">Runs</th>
                <th className="py-2.5 pr-4 font-medium">Size</th>
                <th className="py-2.5 pr-4 font-medium">Last used</th>
                <th className="py-2.5 text-right font-medium" />
              </tr>
            </thead>
            <tbody className="divide-y divide-border">
              {matching.map((c) => {
                const s: ComputeState = computeState(c, now);
                const Icon = c.kind === "serverless" ? Zap : Server;
                return (
                  <tr key={c.id} className="transition-colors hover:bg-card-hover/60">
                    <td className="py-3 pr-4 whitespace-nowrap text-xs text-muted">
                      <span className="inline-flex items-center gap-2">
                        <StateDot state={s} />
                        <span>{stateLabel[s]}</span>
                      </span>
                    </td>
                    <td className="py-3 pr-4 whitespace-nowrap">
                      <span className="inline-flex items-center gap-2 font-medium text-foreground">
                        <Icon className="size-4 text-muted" aria-hidden />
                        <span>{c.name}</span>
                      </span>
                    </td>
                    <td className="py-3 pr-4 whitespace-nowrap text-xs text-muted">
                      {c.kind === "serverless" ? "Serverless" : "Machine"}
                    </td>
                    <td className="py-3 pr-4 whitespace-nowrap text-xs text-muted">
                      {c.kind === "serverless" ? "SQL" : "SQL and jobs"}
                    </td>
                    <td className="py-3 pr-4 whitespace-nowrap text-xs text-muted">{sizeLabel(c)}</td>
                    <td className="py-3 pr-4 whitespace-nowrap text-xs text-muted">
                      {c.last_used_ms ? when(c.last_used_ms) : "never"}
                    </td>
                    <td className="py-3 text-right whitespace-nowrap">{renderActions(c)}</td>
                  </tr>
                );
              })}
            </tbody>
          </table>
        </div>
      ) : (
        <div className="grid gap-3 sm:grid-cols-2 lg:grid-cols-3">
          {matching.map((c) => {
            const s: ComputeState = computeState(c, now);
            const Icon = c.kind === "serverless" ? Zap : Server;
            return (
              <div
                key={c.id}
                className="flex flex-col justify-between gap-3 rounded-xl border border-border bg-card p-4 transition-colors hover:border-border-hover"
              >
                <div className="flex items-start justify-between gap-3">
                  <div className="flex min-w-0 items-start gap-3">
                    <span className="flex size-9 shrink-0 items-center justify-center rounded-lg border border-border bg-card-hover text-foreground">
                      <Icon className="size-4" aria-hidden />
                    </span>
                    <div className="min-w-0">
                      <p className="truncate text-sm font-semibold text-foreground">{c.name}</p>
                      <div className="mt-1 flex items-center gap-1.5 text-xs text-muted">
                        <StateDot state={s} />
                        <span>{stateLabel[s]}</span>
                      </div>
                    </div>
                  </div>
                  <Badge>{c.kind === "serverless" ? "Serverless" : "Machine"}</Badge>
                </div>

                <div className="flex flex-wrap items-center gap-x-3 gap-y-1 text-xs text-muted">
                  <span>{c.kind === "serverless" ? "SQL" : "SQL and jobs"}</span>
                  <span aria-hidden>·</span>
                  <span>{sizeLabel(c)}</span>
                  <span aria-hidden>·</span>
                  <span>{c.last_used_ms ? `Used ${when(c.last_used_ms)}` : "Never used"}</span>
                </div>

                <div className="flex items-center justify-end border-t border-border pt-2.5">
                  {renderActions(c)}
                </div>
              </div>
            );
          })}
        </div>
      )}

      {info && <CreateCompute ws={ws} open={making} onOpenChange={setMaking} onCreated={reload} />}
      <Dialog open={shown !== null} onOpenChange={(o) => !o && setShown(null)}>
        <DialogContent title={`Start the agent on ${shown?.name ?? ""}`} description="This secret is shown once. Keep it in a file only the agent's user can read." className="max-w-xl">
          {shown?.secret && <AgentCommand secret={shown.secret} />}
        </DialogContent>
      </Dialog>
    </Body>
  );
}

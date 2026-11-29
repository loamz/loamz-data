import { useState } from "react";
import * as api from "@/api";
import { Button, Checkbox, toast } from "@/design";
import { useLoad } from "@/hooks";

/** The identity Loamz Agents has in Loamz Data. An agent acts for the person using it, and Data gives the pair only what both may do. */
export const AGENTS_PRINCIPAL = (import.meta.env.VITE_AGENTS_PRINCIPAL as string | undefined) ?? "sp:loamz-agents";

/**
 * Which catalogs an agent may reach. None ticked: no data. What a person then sees through the agent is still only what they may read
 * themselves, with the tables' row filters and masks. Loamz Agents also has to be allowed into a catalog once: someone who manages it can
 * do that here.
 */
export function AgentDataAccess({ ws, chosen, onChange }: { ws: string; chosen: string[]; onChange: (ids: string[]) => void }) {
  const catalogs = useLoad(async () => (await api.list(ws)).filter((s) => s.kind === "catalog"), ws);
  // For each catalog: whether Agents is already allowed in, or null when this person may not see who is.
  const allowed = useLoad(async () => {
    const all = await api.list(ws);
    const pairs = await Promise.all(
      all
        .filter((s) => s.kind === "catalog")
        .map(async (c) => [c.id, await api.grants(ws, c.id).then((held) => // Passing through a catalog (USE) is not reading it: only a grant that includes SELECT counts.
        held.some((g) => g.principal === AGENTS_PRINCIPAL && g.privileges.includes("SELECT")), () => null)] as const),
    );
    return Object.fromEntries(pairs);
  }, `${ws}:allowed`);
  const [busy, setBusy] = useState("");
  const allow = async (id: string) => {
    setBusy(id);
    try {
      // Being a member of the workspace opens no data by itself; the reader grant on this catalog does.
      await api.assignMember(ws, AGENTS_PRINCIPAL, "user").catch((e: unknown) => {
        if (!(e instanceof api.ApiError) || e.status !== 409) throw e;
      });
      await api.assign(ws, id, AGENTS_PRINCIPAL, "reader");
      toast.success("Loamz Agents may now read this catalog.");
      allowed.reload();
    } catch (e) {
      toast.error((e as Error).message);
    } finally {
      setBusy("");
    }
  };

  const items = catalogs.data ?? [];
  return (
    <fieldset className="flex flex-col gap-2">
      <legend className="text-xs font-medium">Data access</legend>
      <p className="text-2xs text-muted">
        Tick the catalogs this agent may reach. It sees only what the person using it may read, with each table's row filters and masks. Nothing
        ticked means no data.
      </p>
      {catalogs.loading && !catalogs.data ? <p className="text-xs text-muted">Loading catalogs…</p> : null}
      {catalogs.error ? <p className="text-xs text-danger" role="alert">{catalogs.error.message}</p> : null}
      <div className="flex max-h-44 flex-col gap-1.5 overflow-y-auto">
        {items.map((c) => {
          const on = chosen.includes(c.id);
          return (
            <div key={c.id} className="flex items-center justify-between gap-2">
              <Checkbox label={c.name} checked={on} onChange={(e) => onChange(e.target.checked ? [...chosen, c.id] : chosen.filter((x) => x !== c.id))} />
              {on && allowed.data?.[c.id] === false && (
                <Button type="button" variant="secondary" size="sm" disabled={busy === c.id} onClick={() => void allow(c.id)}>
                  Allow Agents to read it
                </Button>
              )}
              {on && allowed.data?.[c.id] === null && <span className="text-2xs text-muted">Its manager must let Loamz Agents in</span>}
            </div>
          );
        })}
      </div>
    </fieldset>
  );
}

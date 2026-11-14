import { ShieldCheck, UserMinus } from "lucide-react";
import { useState } from "react";
import { Badge, Button, PageEmpty, Select, confirmAction, toast } from "@/design";
import * as api from "@/api";
import { useLoad } from "@/hooks";
import { Principal } from "./Principal";
import { PrincipalField } from "./PrincipalField";
import { getPrivilegeLabel } from "@/kinds";

const roles = [
  { value: "reader", label: "Reader" },
  { value: "contributor", label: "Contributor" },
  { value: "owner", label: "Owner" },
];

function getMeaning(role: string, kind?: api.Kind): string {
  if (role === "reader") {
    return kind === "function"
      ? "Reader: can look and execute (BROWSE, EXECUTE)."
      : "Reader: can look and read (BROWSE, SELECT, READ VOLUME, EXECUTE).";
  }
  if (role === "contributor") {
    return kind === "schema"
      ? "Contributor: can also change, write and create tables, volumes, experiments, models, prompts, and functions inside."
      : "Contributor: can also change, write and create things inside.";
  }
  return "Owner: can also manage access and drop (MANAGE).";
}

/** What was given on the places above this one, which reaches it too: the answer to "who can see this?" is both lists. */
function useAbove(ws: string, parent: string | undefined) {
  return useLoad(async () => {
    const out: { from: string; held: api.Held }[] = [];
    let at = parent;
    for (let i = 0; at && i < 4; i++) {
      const [node, held] = await Promise.all([api.get(ws, at).catch(() => null), api.grants(ws, at).catch(() => [] as api.Held[])]);
      if (!node) break;
      held.forEach((h) => out.push({ from: node.name, held: h }));
      at = node.parent_id || undefined;
    }
    return out;
  }, `${ws}/${parent ?? "-"}/above`);
}

/** What a person, group or service principal holds on one thing (or on the whole metastore when `id` is "metastore"). Only people who manage it may see or change this. */
export function AccessList({ ws, id, kind, parent }: { ws: string; id: string; kind?: api.Kind; parent?: string }) {
  const held = useLoad(() => api.grants(ws, id), `${ws}/${id}`);
  const above = useAbove(ws, parent);
  const [principal, setPrincipal] = useState("");
  const [role, setRole] = useState("reader");
  const [busy, setBusy] = useState(false);

  if (held.error && held.error.status < 500 && !held.data) {
    return (
      <PageEmpty icon={ShieldCheck} title="Only managers can see who has access">
        Ask an owner of this, or an account admin, to give you the Owner role.
      </PageEmpty>
    );
  }
  const items = held.data ?? [];

  return (
    <div className="space-y-4">
      <form
        className="flex flex-wrap items-center gap-2"
        onSubmit={async (e) => {
          e.preventDefault();
          if (!principal) return;
          setBusy(true);
          try {
            await api.assign(ws, id, principal, role as api.Role);
            toast.success("Access given");
            held.reload();
          } catch (err) {
            toast.error("Could not give access", (err as Error).message);
          } finally {
            setBusy(false);
          }
        }}
      >
        <PrincipalField onChange={setPrincipal} className="min-w-72" />
        <Select
          className="w-40"
          aria-label="Role"
          value={role}
          onValueChange={setRole}
          options={roles}
        />
        <Button variant="primary" type="submit" disabled={busy || !principal}>
          Give access
        </Button>
      </form>
      <p className="px-1 text-xs text-muted">{getMeaning(role, kind)}</p>

      <div className="divide-y divide-border rounded-xl border border-border bg-background/40">
        {items.length === 0 && !held.loading && (
          <p className="px-4 py-6 text-center text-xs text-muted">
            Nobody has been given access here directly.{(above.data?.length ?? 0) > 0 ? "" : " Access given on a place above it still reaches here."}
          </p>
        )}
        {items.map((h) => (
          <div key={h.principal} className="flex items-center gap-3 px-4 py-2.5">
            <div className="min-w-0 flex-1">
              <Principal id={h.principal} />
              <div className="mt-1 flex flex-wrap gap-1">
                {h.privileges.map((p) => (
                  <Badge
                    key={p}
                    tone={p === "MANAGE" || p === "ALL_PRIVILEGES" ? "accent" : "neutral"}
                  >
                    {getPrivilegeLabel(p)}
                  </Badge>
                ))}
              </div>
            </div>
            <Button
              variant="danger"
              size="icon-sm"
              aria-label={`Remove access for ${h.principal}`}
              onClick={async () => {
                if (
                  !(await confirmAction({
                    title: "Remove this access?",
                    description: "They lose everything they were given directly here.",
                    confirmLabel: "Remove",
                    danger: true,
                  }))
                )
                  return;
                try {
                  await api.revoke(ws, id, h.principal);
                  held.reload();
                } catch (err) {
                  toast.error("Could not remove access", (err as Error).message);
                }
              }}
            >
              <UserMinus />
            </Button>
          </div>
        ))}
      </div>

      {(above.data?.length ?? 0) > 0 && (
        <div className="space-y-2">
          <h3 className="px-1 text-sm font-semibold">Also reaches here from above</h3>
          <div className="divide-y divide-border rounded-xl border border-border bg-background/40">
            {above.data?.map(({ from, held: h }) => (
              <div key={`${from}/${h.principal}`} className="flex items-center gap-3 px-4 py-2.5">
                <div className="min-w-0 flex-1">
                  <Principal id={h.principal} />
                  <div className="mt-1 flex flex-wrap gap-1">
                    {h.privileges.map((p) => (
                      <Badge key={p} tone={p === "MANAGE" || p === "ALL_PRIVILEGES" ? "accent" : "neutral"}>
                        {getPrivilegeLabel(p)}
                      </Badge>
                    ))}
                  </div>
                </div>
                <span className="shrink-0 text-xs text-muted">given on {from}</span>
              </div>
            ))}
          </div>
        </div>
      )}
    </div>
  );
}

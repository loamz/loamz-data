import { ChevronRight, Database, FileCode2, FolderTree, TerminalSquare, Upload, type LucideIcon } from "lucide-react";
import { Body, DataTable, ObjectHeader, Page, PageEmpty, type Column } from "@/design";
import * as api from "@/api";
import { agentsUrl } from "@/agents";
import { Ask } from "@/components/Ask";
import { Principal } from "@/components/Principal";
import { StateBadge } from "@/components/RunBits";
import { when } from "@/format";
import { useLoad } from "@/hooks";
import { kindIcon, kindLabel } from "@/kinds";
import { recents, type Recent } from "@/recents";
import { go } from "@/route";
import { openInEditor } from "@/sqlTabs";

/** The front door of one workspace: what you opened lately, and the catalogs you can reach. */
export function WorkspaceOverview({ ws }: { ws: string; me: api.Me | undefined }) {
  const w = useLoad(() => api.workspace(ws), ws);
  const catalogs = useLoad(() => api.list(ws, ""), ws);
  const runs = useLoad(() => api.runs(ws, { limit: 6 }), ws);
  const queries = useLoad(() => api.savedQueries(ws), ws);
  if (w.error) {
    return (
      <Page title="Workspace not found">
        <PageEmpty icon={Database} title="This workspace isn't here, or you are not part of it">
          Check the address.
        </PageEmpty>
      </Page>
    );
  }
  const lately = recents(ws);
  const open = (id: string) => go({ screen: "catalog", ws, id });
  const recentColumns: Column<Recent>[] = [
    { key: "name", header: "Name", width: "fill", cell: (r) => <Named kind={r.kind} name={r.name} /> },
    { key: "kind", header: "Type", cell: (r) => kindLabel[r.kind] },
    { key: "at", header: "Opened", cell: (r) => when(r.at) },
  ];
  const catalogColumns: Column<api.Securable>[] = [
    { key: "name", header: "Name", width: "fill", cell: (c) => <Named kind="catalog" name={c.name} /> },
    { key: "owner", header: "Owner", cell: (c) => <Principal id={c.owner} /> },
    { key: "created", header: "Created", cell: (c) => when(c.created_ms) },
  ];
  const runColumns: Column<api.Run>[] = [
    { key: "state", header: "Status", cell: (r) => <StateBadge state={r.state} /> },
    { key: "title", header: "What ran", width: "fill", cell: (r) => <span className="truncate font-medium text-accent">{r.title}</span> },
    { key: "by", header: "By", cell: (r) => <Principal id={`user:${r.on_behalf_of || r.requested_by}`} /> },
    { key: "at", header: "Started", cell: (r) => when(r.created_ms) },
  ];
  const queryColumns: Column<api.SavedQuery>[] = [
    { key: "name", header: "Name", width: "fill", cell: (q) => <span className="truncate font-medium text-accent">{q.name}</span> },
    { key: "at", header: "Changed", cell: (q) => when(q.updated_ms) },
  ];
  const starts: { icon: LucideIcon; title: string; text: string; run: () => void }[] = [
    { icon: TerminalSquare, title: "Ask a question in SQL", text: "Open the editor and query a table.", run: () => go({ screen: "sql", ws }) },
    { icon: Upload, title: "Bring data in", text: "Turn a file or folder into a table.", run: () => go({ screen: "jobs", ws }) },
    { icon: FolderTree, title: "Write and run a file", text: "Python or SQL, kept in a volume.", run: () => go({ screen: "files", ws }) },
  ];
  return (
    <Body>
      <ObjectHeader title={w.data?.name ?? "Workspace"} />
      <section className="grid gap-3 sm:grid-cols-3">
        {starts.map(({ icon: Icon, title, text, run }) => (
          <button key={title} type="button" onClick={run} className="flex cursor-pointer items-start gap-3 rounded-xl border border-border bg-card p-4 text-left transition-colors hover:bg-card-hover">
            <Icon className="mt-0.5 shrink-0 text-accent" aria-hidden />
            <span className="min-w-0 flex-1">
              <span className="block text-sm font-semibold text-foreground">{title}</span>
              <span className="block text-xs text-muted">{text}</span>
            </span>
            <ChevronRight className="mt-0.5 shrink-0 text-muted" aria-hidden />
          </button>
        ))}
      </section>
      {agentsUrl && <Ask base={agentsUrl} ws={ws} catalogs={(catalogs.data ?? []).map((c) => c.name)} />}
      {lately.length > 0 && (
        <section className="flex flex-col gap-2">
          <h2 className="text-sm font-semibold">Recents</h2>
          <DataTable columns={recentColumns} rows={lately} rowKey={(r) => r.id} onOpen={(r) => open(r.id)} />
        </section>
      )}
      {(runs.data?.length ?? 0) > 0 && (
        <section className="flex flex-col gap-2">
          <div className="flex items-baseline justify-between">
            <h2 className="text-sm font-semibold">Recent activity</h2>
            <button type="button" className="cursor-pointer text-xs text-accent hover:underline" onClick={() => go({ screen: "history", ws })}>
              Query history
            </button>
          </div>
          <DataTable columns={runColumns} rows={runs.data ?? []} rowKey={(r) => r.id} onOpen={(r) => go({ screen: "run", ws, id: r.id })} />
        </section>
      )}
      {(queries.data?.length ?? 0) > 0 && (
        <section className="flex flex-col gap-2">
          <div className="flex items-baseline justify-between">
            <h2 className="inline-flex items-center gap-1.5 text-sm font-semibold">
              <FileCode2 className="text-muted" aria-hidden /> Saved queries
            </h2>
            <button type="button" className="cursor-pointer text-xs text-accent hover:underline" onClick={() => go({ screen: "queries", ws })}>
              All queries
            </button>
          </div>
          <DataTable columns={queryColumns} rows={(queries.data ?? []).slice(0, 5)} rowKey={(q) => q.id} onOpen={(q) => openInEditor(ws, q.sql, q.name)} />
        </section>
      )}
      <section className="flex flex-col gap-2">
        <h2 className="text-sm font-semibold">Catalogs</h2>
        <DataTable columns={catalogColumns} rows={catalogs.data ?? []} rowKey={(c) => c.id} onOpen={(c) => open(c.id)} empty="No catalogs yet. Make one in the Catalog." />
      </section>
    </Body>
  );
}

export function Named({ kind, name }: { kind: api.Kind; name: string }) {
  const Icon = kindIcon[kind];
  return (
    <span className="inline-flex min-w-0 items-center gap-2">
      <Icon className="shrink-0 text-muted" aria-hidden />
      <span className="truncate font-medium text-accent">{name}</span>
    </span>
  );
}

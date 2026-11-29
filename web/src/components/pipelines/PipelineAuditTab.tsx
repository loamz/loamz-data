import { ScrollText } from "lucide-react";
import { PageEmpty } from "@/design";
import { useLoad } from "@/hooks";
import { useNames } from "@/names";
import * as api from "@/api";
import { when } from "@/format";

function describe(action: string, outcome: string): string {
  if (outcome === "denied") return `tried to ${action} (denied)`;
  switch (action) {
    case "create.pipeline":
    case "create":
    case "pipeline.create":
      return "created the pipeline";
    case "update":
    case "pipeline.update":
      return "changed the definition";
    case "drop":
    case "pipeline.drop":
      return "dropped the pipeline";
    case "run":
    case "pipeline.run":
      return "triggered a run";
    case "cancel":
    case "pipeline.cancel":
      return "cancelled a run";
    case "pause":
    case "pipeline.pause":
      return "paused the schedule";
    case "pipeline.backfill":
      return "backfilled past runs";
    case "pipeline.retry":
      return "retried a step";
    case "resume":
    case "pipeline.resume":
      return "resumed the schedule";
    default:
      return `${action} (${outcome})`;
  }
}

export function PipelineAuditTab({
  org,
  ws,
  id,
}: {
  org: string;
  ws: string;
  id: string;
}) {
  const trail = useLoad(async () => (org ? await api.audit(org, 100, id) : []), `${org}:${id}`);

  const all = trail.data ?? [];
  const names = useNames(ws, all.map((e) => e.target));

  if (trail.loading && !trail.data) {
    return <p className="py-4 text-xs text-muted">Loading audit entries…</p>;
  }

  if (trail.error) {
    return (
      <PageEmpty icon={ScrollText} title="The audit trail is for account admins">
        Ask an account admin who changed or ran this pipeline.
      </PageEmpty>
    );
  }

  if (all.length === 0) {
    return (
      <PageEmpty icon={ScrollText} title="No activity recorded">
        Activity on this pipeline will appear here.
      </PageEmpty>
    );
  }

  return (
    <div className="divide-y divide-border rounded-xl border border-border bg-background/40">
      {all.map((e) => (
        <div key={e.seq} className="flex items-center gap-3 px-4 py-2.5">
          <div className="min-w-0 flex-1">
            <p className="truncate text-sm text-foreground">
              <span className="font-medium" title={e.actor}>
                {e.actor.length > 20 ? `${e.actor.slice(0, 8)}…` : e.actor}
              </span>
              {e.on_behalf_of && (
                <span className="text-muted">
                  {" "}for <span title={e.on_behalf_of}>{e.on_behalf_of.slice(0, 8)}…</span>
                </span>
              )}
              <span className="text-muted"> · </span>
              {describe(e.action, e.outcome)}
            </p>
            <p className="truncate text-xs text-muted" title={e.target}>
              {names[e.target] || e.target}
            </p>
          </div>
          <span className="shrink-0 text-xs text-muted">{when(e.at_ms)}</span>
        </div>
      ))}
    </div>
  );
}

import { ScrollText } from "lucide-react";
import { PageEmpty } from "@/design";
import { useLoad } from "@/hooks";
import { Principal } from "@/components/Principal";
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
  id,
}: {
  org: string;
  id: string;
}) {
  const trail = useLoad(async () => (org ? await api.audit(org, 100, id) : []), `${org}:${id}`);

  const all = trail.data ?? [];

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
          <div className="flex min-w-0 flex-1 flex-wrap items-center gap-x-2 gap-y-1 text-sm text-foreground">
            <Principal id={e.actor} />
            {e.on_behalf_of && (
              <span className="inline-flex items-center gap-1.5 text-muted">
                for <Principal id={e.on_behalf_of} />
              </span>
            )}
            <span className="text-muted">{describe(e.action, e.outcome)}</span>
          </div>
          <span className="shrink-0 text-xs text-muted">{when(e.at_ms)}</span>
        </div>
      ))}
    </div>
  );
}

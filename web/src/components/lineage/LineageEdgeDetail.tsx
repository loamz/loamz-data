import { ExternalLink, Workflow, X, Play, Clock, ArrowRight } from "lucide-react";
import { Badge, Button } from "@/design";
import { Principal } from "@/components/Principal";
import { when } from "@/format";
import { go } from "@/route";
import type { LayoutEdge } from "./LineageGraphLayout";

export function LineageEdgeDetail({
  ws,
  edge,
  onClose,
}: {
  ws: string;
  edge: LayoutEdge;
  onClose: () => void;
}) {
  const isPipeline = edge.via.kind === "pipeline";
  const isRun = edge.via.kind === "run" || edge.via.kind === "job";

  const openVia = () => {
    if (isPipeline) {
      go({ screen: "pipeline", ws, id: edge.via.id });
    } else if (isRun) {
      go({ screen: "run", ws, id: edge.via.id });
    }
  };

  return (
    <div className="rounded-xl border border-border bg-card p-4 shadow-sm animate-in fade-in-50">
      <div className="flex items-center justify-between border-b border-border pb-3">
        <div className="flex items-center gap-2">
          {isPipeline ? (
            <Workflow className="size-4 text-muted" />
          ) : (
            <Play className="size-4 text-muted" />
          )}
          <h4 className="text-sm font-semibold text-foreground">
            Lineage Connection
          </h4>
          <Badge tone="neutral" className="uppercase text-2xs">
            {edge.via.kind}
          </Badge>
        </div>
        <Button variant="ghost" size="sm" onClick={onClose} aria-label="Close connection details">
          <X className="size-4" />
        </Button>
      </div>

      <div className="mt-3 grid grid-cols-1 gap-4 text-xs md:grid-cols-2">
        <div className="space-y-2">
          <div>
            <span className="font-semibold text-muted">Created by:</span>
            <div className="mt-1 flex items-center gap-1.5 font-medium text-foreground">
              {isPipeline || isRun ? (
                <button
                  type="button"
                  onClick={openVia}
                  className="inline-flex cursor-pointer items-center gap-1 text-foreground hover:underline"
                >
                  <span>{edge.via.name}</span>
                  <ExternalLink className="size-3" />
                </button>
              ) : (
                <span>{edge.via.name}</span>
              )}
            </div>
          </div>

          {edge.via.who && (
            <div>
              <span className="font-semibold text-muted">Executed by:</span>
              <div className="mt-1">
                <Principal id={edge.via.who} />
              </div>
            </div>
          )}
        </div>

        <div className="space-y-2">
          <div>
            <span className="font-semibold text-muted">Last run:</span>
            <div className="mt-1 flex items-center gap-1 text-foreground">
              <Clock className="size-3 text-muted" />
              <span>{when(edge.last_ms)}</span>
            </div>
          </div>

          <div>
            <span className="font-semibold text-muted">Activity count:</span>
            <div className="mt-1 text-foreground">
              {edge.count} {edge.count === 1 ? "run" : "runs"} recorded
            </div>
          </div>
        </div>
      </div>

      {edge.srcNode && edge.dstNode && (
        <div className="mt-4 flex items-center gap-2 rounded-lg bg-background/50 p-2 text-2xs text-muted">
          <span className="font-mono text-foreground">{edge.srcNode.name}</span>
          <ArrowRight className="size-3 text-muted shrink-0" />
          <span className="font-mono text-foreground">{edge.dstNode.name}</span>
        </div>
      )}
    </div>
  );
}

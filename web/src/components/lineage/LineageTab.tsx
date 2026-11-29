import { useState } from "react";
import {
  RotateCw,
  GitBranch,
  ArrowRight,
  ArrowLeft,
  ArrowLeftRight,
  AlertTriangle,
} from "lucide-react";
import { Button, PageEmpty } from "@/design";
import * as api from "@/api";
import { useLoad } from "@/hooks";
import { LineageGraph } from "./LineageGraph";
import { LineageEdgeDetail } from "./LineageEdgeDetail";
import type { LayoutEdge } from "./LineageGraphLayout";

export function LineageTab({
  ws,
  item,
  onOpen,
}: {
  ws: string;
  item: api.Securable;
  onOpen: (id: string | null) => void;
}) {
  const [depth, setDepth] = useState<number>(2);
  const [direction, setDirection] = useState<"both" | "up" | "down">("both");
  const [selectedEdge, setSelectedEdge] = useState<LayoutEdge | null>(null);

  const lineageLoad = useLoad(
    () => api.getLineage(ws, item.id, { direction, depth }),
    `${ws}/securables/${item.id}/lineage?dir=${direction}&depth=${depth}`,
  );

  if (lineageLoad.loading && !lineageLoad.data) {
    return (
      <div className="flex h-48 items-center justify-center text-xs text-muted">
        <div className="flex items-center gap-2">
          <RotateCw className="size-4 animate-spin text-muted" />
          <span>Tracing lineage…</span>
        </div>
      </div>
    );
  }

  if (lineageLoad.error) {
    const is404 =
      lineageLoad.error.message.includes("404") ||
      lineageLoad.error.message.includes("not found");

    if (is404) {
      return (
        <PageEmpty
          icon={GitBranch}
          title="Lineage not available"
        >
          You don't have permission to browse lineage for this {item.kind}, or it was not found.
        </PageEmpty>
      );
    }

    return (
      <PageEmpty
        icon={AlertTriangle}
        title="Could not load lineage"
        action={
          <Button variant="secondary" onClick={() => lineageLoad.reload()}>
            Retry
          </Button>
        }
      >
        {lineageLoad.error.message}
      </PageEmpty>
    );
  }

  const data = lineageLoad.data;
  const nodes = data?.nodes ?? [];
  const edges = data?.edges ?? [];

  // If no edges exist and only center node (or no nodes) is present, show empty state
  const isEmpty = edges.length === 0;

  return (
    <div className="space-y-4">
      {/* Lineage controls */}
      <div className="flex flex-wrap items-center justify-between gap-3 border-b border-border pb-3">
        <div className="flex flex-wrap items-center gap-2">
          {/* Direction toggle */}
          <div className="flex items-center rounded-lg border border-border bg-background p-0.5 text-xs">
            <button
              type="button"
              onClick={() => {
                setDirection("both");
                setSelectedEdge(null);
              }}
              className={`inline-flex cursor-pointer items-center gap-1.5 rounded-md px-2.5 py-1 text-xs font-medium transition-colors ${
                direction === "both"
                  ? "bg-card text-foreground shadow-sm"
                  : "text-muted hover:text-foreground"
              }`}
            >
              <ArrowLeftRight className="size-4" /> Both
            </button>
            <button
              type="button"
              onClick={() => {
                setDirection("up");
                setSelectedEdge(null);
              }}
              className={`inline-flex cursor-pointer items-center gap-1.5 rounded-md px-2.5 py-1 text-xs font-medium transition-colors ${
                direction === "up"
                  ? "bg-card text-foreground shadow-sm"
                  : "text-muted hover:text-foreground"
              }`}
            >
              <ArrowLeft className="size-4" /> Upstream
            </button>
            <button
              type="button"
              onClick={() => {
                setDirection("down");
                setSelectedEdge(null);
              }}
              className={`inline-flex cursor-pointer items-center gap-1.5 rounded-md px-2.5 py-1 text-xs font-medium transition-colors ${
                direction === "down"
                  ? "bg-card text-foreground shadow-sm"
                  : "text-muted hover:text-foreground"
              }`}
            >
              <ArrowRight className="size-4" /> Downstream
            </button>
          </div>

          {/* Depth selector */}
          <div className="flex items-center gap-1.5 pl-2 text-xs text-muted">
            <span>Depth:</span>
            <div className="flex items-center rounded-lg border border-border bg-background p-0.5">
              {[1, 2, 3].map((d) => (
                <button
                  key={d}
                  type="button"
                  onClick={() => {
                    setDepth(d);
                    setSelectedEdge(null);
                  }}
                  className={`size-6 cursor-pointer rounded-md text-xs font-medium transition-colors ${
                    depth === d
                      ? "bg-card text-foreground shadow-sm"
                      : "text-muted hover:text-foreground"
                  }`}
                >
                  {d}
                </button>
              ))}
            </div>
          </div>
        </div>

        <div className="flex items-center gap-2">
          <Button
            variant="ghost"
            size="sm"
            onClick={() => lineageLoad.reload()}
            title="Refresh lineage graph"
          >
            <RotateCw className="size-3.5" /> Refresh
          </Button>
        </div>
      </div>

      {isEmpty ? (
        <PageEmpty
          icon={GitBranch}
          title={`No lineage recorded for ${item.name}`}
        >
          Lineage connections are captured automatically when pipelines, SQL queries, jobs, or import tasks read or write this {item.kind}.
        </PageEmpty>
      ) : (
        <div className="space-y-4">
          <LineageGraph
            centerId={item.id}
            nodes={nodes}
            edges={edges}
            selectedEdge={selectedEdge}
            onSelectEdge={setSelectedEdge}
            onOpenNode={(id) => onOpen(id)}
          />

          {selectedEdge && (
            <LineageEdgeDetail
              ws={ws}
              edge={selectedEdge}
              onClose={() => setSelectedEdge(null)}
            />
          )}
        </div>
      )}
    </div>
  );
}

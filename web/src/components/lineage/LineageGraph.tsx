import { useMemo } from "react";
import {
  Table2,
  Folder,
  Eye,
  Box,
  Layers,
  Globe,
  Database,
  type LucideIcon,
} from "lucide-react";
import type { LineageNode, LineageEdge } from "@/api";
import {
  computeGraphLayout,
  type LayoutNode,
  type LayoutEdge,
} from "./LineageGraphLayout";

export function getKindIcon(kind: string): LucideIcon {
  switch (kind) {
    case "table":
      return Table2;
    case "view":
      return Eye;
    case "volume":
      return Folder;
    case "model":
      return Box;
    case "feature_view":
      return Layers;
    case "endpoint":
      return Globe;
    default:
      return Database;
  }
}

export function getKindLabel(kind: string): string {
  switch (kind) {
    case "table":
      return "Table";
    case "view":
      return "View";
    case "volume":
      return "Volume";
    case "model":
      return "Model";
    case "feature_view":
      return "Feature View";
    case "endpoint":
      return "Endpoint";
    default:
      return kind.charAt(0).toUpperCase() + kind.slice(1);
  }
}

export function LineageGraph({
  centerId,
  nodes,
  edges,
  selectedEdge,
  onSelectEdge,
  onOpenNode,
}: {
  centerId: string;
  nodes: LineageNode[];
  edges: LineageEdge[];
  selectedEdge: LayoutEdge | null;
  onSelectEdge: (edge: LayoutEdge | null) => void;
  onOpenNode: (id: string) => void;
}) {
  const layout = useMemo(
    () => computeGraphLayout(centerId, nodes, edges),
    [centerId, nodes, edges],
  );

  return (
    <div className="relative w-full overflow-x-auto rounded-xl border border-border bg-card p-4">
      <svg
        viewBox={`0 0 ${layout.width} ${layout.height}`}
        style={{ minWidth: `${layout.width}px`, height: `${layout.height}px` }}
        className="block select-none font-sans"
        onClick={() => onSelectEdge(null)}
      >
        <defs>
          {/* Arrowhead marker for normal edges */}
          <marker
            id="arrowhead"
            viewBox="0 0 10 10"
            refX="9"
            refY="5"
            markerWidth="6"
            markerHeight="6"
            orient="auto"
          >
            <path
              d="M 0 1 L 9 5 L 0 9 z"
              className="fill-border"
            />
          </marker>

          {/* Arrowhead marker for selected/hovered edges */}
          <marker
            id="arrowhead-selected"
            viewBox="0 0 10 10"
            refX="9"
            refY="5"
            markerWidth="6"
            markerHeight="6"
            orient="auto"
          >
            <path
              d="M 0 1 L 9 5 L 0 9 z"
              className="fill-accent"
            />
          </marker>
        </defs>

        {/* Layer background columns indicators */}
        <g className="layers-guide opacity-40">
          {layout.nodes.map((n) => (
            <line
              key={`guide-${n.id}`}
              x1={n.x + n.width / 2}
              y1={20}
              x2={n.x + n.width / 2}
              y2={layout.height - 20}
              className="stroke-border/40"
              strokeDasharray="4 4"
            />
          ))}
        </g>

        {/* Edges */}
        <g className="edges">
          {layout.edges.map((edge, idx) => {
            const isSelected =
              selectedEdge &&
              selectedEdge.src === edge.src &&
              selectedEdge.dst === edge.dst &&
              selectedEdge.via.id === edge.via.id;

            return (
              <g
                key={`edge-${edge.src}-${edge.dst}-${idx}`}
                className="group cursor-pointer"
                onClick={(e) => {
                  e.stopPropagation();
                  onSelectEdge(edge);
                }}
              >
                {/* Wide invisible hit area for easy clickability */}
                <path
                  d={edge.path}
                  fill="none"
                  stroke="transparent"
                  strokeWidth="20"
                />

                {/* Visible curve */}
                <path
                  d={edge.path}
                  fill="none"
                  markerEnd={isSelected ? "url(#arrowhead-selected)" : "url(#arrowhead)"}
                  className={`transition-colors ${
                    isSelected
                      ? "stroke-accent stroke-2"
                      : "stroke-border group-hover:stroke-accent/70 stroke-[1.5]"
                  }`}
                />

                {/* Edge midpoint badge with via name */}
                <g
                  transform={`translate(${edge.midX}, ${edge.midY})`}
                  className="pointer-events-auto"
                >
                  <rect
                    x="-45"
                    y="-10"
                    width="90"
                    height="20"
                    rx="10"
                    className={`transition-colors ${
                      isSelected
                        ? "fill-accent stroke-accent"
                        : "fill-card stroke-border group-hover:stroke-accent"
                    }`}
                  />
                  <text
                    x="0"
                    y="3"
                    textAnchor="middle"
                    className={`text-[10px] font-mono select-none ${
                      isSelected ? "fill-accent-foreground font-semibold" : "fill-muted group-hover:fill-foreground"
                    }`}
                  >
                    {edge.via.name.length > 12
                      ? `${edge.via.name.slice(0, 11)}…`
                      : edge.via.name}
                  </text>
                </g>
              </g>
            );
          })}
        </g>

        {/* Nodes */}
        <g className="nodes">
          {layout.nodes.map((node) => {
            const Icon = getKindIcon(node.kind);
            const label = getKindLabel(node.kind);

            return (
              <g
                key={`node-${node.id}`}
                transform={`translate(${node.x}, ${node.y})`}
                className="group cursor-pointer select-none"
                onClick={(e) => {
                  e.stopPropagation();
                  if (!node.isCenter) {
                    onOpenNode(node.id);
                  }
                }}
              >
                {/* Node Box */}
                <rect
                  width={node.width}
                  height={node.height}
                  rx="10"
                  className={`transition-all ${
                    node.isCenter
                      ? "fill-card stroke-accent stroke-2 shadow-sm"
                      : "fill-card stroke-border hover:stroke-accent group-hover:shadow-md stroke-1"
                  }`}
                />

                {/* Node content: Icon, Title, Kind badge */}
                <foreignObject
                  x="0"
                  y="0"
                  width={node.width}
                  height={node.height}
                  className="pointer-events-none p-2.5"
                >
                  <div className="flex h-full flex-col justify-between">
                    <div className="flex items-center justify-between gap-1">
                      <div className="flex min-w-0 items-center gap-1.5">
                        <Icon
                          className={`size-3.5 shrink-0 ${
                            node.isCenter ? "text-accent" : "text-muted group-hover:text-foreground"
                          }`}
                        />
                        <span
                          className={`truncate text-xs font-semibold ${
                            node.isCenter
                              ? "text-accent"
                              : "text-foreground group-hover:text-accent"
                          }`}
                          title={node.path || node.name}
                        >
                          {node.name}
                        </span>
                      </div>
                      {node.isCenter && (
                        <span className="shrink-0 rounded bg-accent/15 px-1 py-0.5 text-[9px] font-medium text-accent uppercase">
                          Current
                        </span>
                      )}
                    </div>

                    <div className="flex items-center justify-between text-[10px] text-muted">
                      <span>{label}</span>
                      <span className="truncate max-w-[100px] text-muted/70 font-mono text-[9px]">
                        {node.path}
                      </span>
                    </div>
                  </div>
                </foreignObject>
              </g>
            );
          })}
        </g>
      </svg>
    </div>
  );
}

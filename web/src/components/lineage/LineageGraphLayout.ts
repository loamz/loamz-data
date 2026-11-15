import type { LineageNode, LineageEdge } from "@/api";

export interface LayoutNode extends LineageNode {
  x: number;
  y: number;
  width: number;
  height: number;
  layer: number;
  colIndex: number;
  isCenter: boolean;
}

export interface LayoutEdge extends LineageEdge {
  path: string;
  midX: number;
  midY: number;
  srcNode?: LayoutNode;
  dstNode?: LayoutNode;
}

export interface GraphLayoutResult {
  nodes: LayoutNode[];
  edges: LayoutEdge[];
  width: number;
  height: number;
}

export const NODE_WIDTH = 200;
export const NODE_HEIGHT = 56;
export const COL_GAP = 96;
export const ROW_GAP = 24;
export const PADDING_X = 40;
export const PADDING_Y = 40;

/**
 * Assigns layers to nodes relative to the center node.
 * Center is layer 0. Upstream nodes are negative (-1, -2, -3).
 * Downstream nodes are positive (+1, +2, +3).
 */
export function computeNodeLayers(
  centerId: string,
  nodes: LineageNode[],
  edges: LineageEdge[],
): Map<string, number> {
  const layers = new Map<string, number>();
  const nodeMap = new Map<string, LineageNode>();
  for (const n of nodes) {
    nodeMap.set(n.id, n);
  }

  layers.set(centerId, 0);

  // Adjacency maps
  const incoming = new Map<string, LineageEdge[]>();
  const outgoing = new Map<string, LineageEdge[]>();

  for (const e of edges) {
    if (!incoming.has(e.dst)) incoming.set(e.dst, []);
    incoming.get(e.dst)!.push(e);

    if (!outgoing.has(e.src)) outgoing.set(e.src, []);
    outgoing.get(e.src)!.push(e);
  }

  // Traverse upstream (negative layers) via BFS
  const upQueue: string[] = [centerId];
  const upVisited = new Set<string>([centerId]);

  while (upQueue.length > 0) {
    const cur = upQueue.shift()!;
    const curLayer = layers.get(cur) ?? 0;
    const inEdges = incoming.get(cur) ?? [];

    for (const edge of inEdges) {
      const srcId = edge.src;
      if (!nodeMap.has(srcId)) continue;
      const targetLayer = curLayer - 1;

      if (!layers.has(srcId) || (layers.get(srcId)! > targetLayer)) {
        layers.set(srcId, targetLayer);
      }

      if (!upVisited.has(srcId)) {
        upVisited.add(srcId);
        upQueue.push(srcId);
      }
    }
  }

  // Traverse downstream (positive layers) via BFS
  const downQueue: string[] = [centerId];
  const downVisited = new Set<string>([centerId]);

  while (downQueue.length > 0) {
    const cur = downQueue.shift()!;
    const curLayer = layers.get(cur) ?? 0;
    const outEdges = outgoing.get(cur) ?? [];

    for (const edge of outEdges) {
      const dstId = edge.dst;
      if (!nodeMap.has(dstId)) continue;
      const targetLayer = curLayer + 1;

      if (!layers.has(dstId) || (layers.get(dstId)! < targetLayer)) {
        layers.set(dstId, targetLayer);
      }

      if (!downVisited.has(dstId)) {
        downVisited.add(dstId);
        downQueue.push(dstId);
      }
    }
  }

  // Any remaining disconnected nodes get layer 0
  for (const n of nodes) {
    if (!layers.has(n.id)) {
      layers.set(n.id, 0);
    }
  }

  return layers;
}

/**
 * Computes 2D layout coordinates for a left-to-right DAG.
 */
export function computeGraphLayout(
  centerId: string,
  nodes: LineageNode[],
  edges: LineageEdge[],
): GraphLayoutResult {
  if (nodes.length === 0) {
    return { nodes: [], edges: [], width: 400, height: 200 };
  }

  const layers = computeNodeLayers(centerId, nodes, edges);

  // Determine min and max layers
  let minLayer = 0;
  let maxLayer = 0;
  for (const l of layers.values()) {
    if (l < minLayer) minLayer = l;
    if (l > maxLayer) maxLayer = l;
  }

  // Group nodes by column index (0 to numCols - 1)
  const columns = new Map<number, LineageNode[]>();
  for (const n of nodes) {
    const layer = layers.get(n.id) ?? 0;
    const colIdx = layer - minLayer;
    if (!columns.has(colIdx)) columns.set(colIdx, []);
    columns.get(colIdx)!.push(n);
  }

  const numCols = maxLayer - minLayer + 1;

  // Find max column height for vertical centering
  let maxColHeight = 0;
  for (const colNodes of columns.values()) {
    const h = colNodes.length * NODE_HEIGHT + (colNodes.length - 1) * ROW_GAP;
    if (h > maxColHeight) maxColHeight = h;
  }
  maxColHeight = Math.max(maxColHeight, NODE_HEIGHT);

  // Position nodes
  const layoutNodeMap = new Map<string, LayoutNode>();
  const layoutNodes: LayoutNode[] = [];

  for (let c = 0; c < numCols; c++) {
    const colNodes = columns.get(c) ?? [];
    const colHeight = colNodes.length * NODE_HEIGHT + Math.max(colNodes.length - 1, 0) * ROW_GAP;
    const startY = PADDING_Y + (maxColHeight - colHeight) / 2;
    const x = PADDING_X + c * (NODE_WIDTH + COL_GAP);

    for (let r = 0; r < colNodes.length; r++) {
      const node = colNodes[r];
      const y = startY + r * (NODE_HEIGHT + ROW_GAP);
      const layer = layers.get(node.id) ?? 0;

      const layoutNode: LayoutNode = {
        ...node,
        x,
        y,
        width: NODE_WIDTH,
        height: NODE_HEIGHT,
        layer,
        colIndex: c,
        isCenter: node.id === centerId,
      };

      layoutNodeMap.set(node.id, layoutNode);
      layoutNodes.push(layoutNode);
    }
  }

  // Compute edge paths and midpoints
  const layoutEdges: LayoutEdge[] = [];

  for (const edge of edges) {
    const srcNode = layoutNodeMap.get(edge.src);
    const dstNode = layoutNodeMap.get(edge.dst);

    // If either node is missing (e.g. filtered out / hidden), omit edge
    if (!srcNode || !dstNode) continue;

    const x1 = srcNode.x + NODE_WIDTH;
    const y1 = srcNode.y + NODE_HEIGHT / 2;
    const x2 = dstNode.x;
    const y2 = dstNode.y + NODE_HEIGHT / 2;

    let path = "";
    let midX = (x1 + x2) / 2;
    let midY = (y1 + y2) / 2;

    if (x2 > x1) {
      const dx = x2 - x1;
      const cpOffset = dx * 0.5;
      path = `M ${x1} ${y1} C ${x1 + cpOffset} ${y1}, ${x2 - cpOffset} ${y2}, ${x2} ${y2}`;
    } else {
      // Loopback or same column
      const loopOffset = 50;
      path = `M ${x1} ${y1} C ${x1 + loopOffset} ${y1 - loopOffset}, ${x2 - loopOffset} ${y2 - loopOffset}, ${x2} ${y2}`;
      midY -= 20;
    }

    layoutEdges.push({
      ...edge,
      path,
      midX,
      midY,
      srcNode,
      dstNode,
    });
  }

  const totalWidth = PADDING_X * 2 + numCols * NODE_WIDTH + Math.max(numCols - 1, 0) * COL_GAP;
  const totalHeight = PADDING_Y * 2 + maxColHeight;

  return {
    nodes: layoutNodes,
    edges: layoutEdges,
    width: Math.max(totalWidth, 500),
    height: Math.max(totalHeight, 260),
  };
}

type Json = Record<string, unknown>;

const object = (value: unknown): Json => (value && typeof value === "object" && !Array.isArray(value) ? value as Json : {});
const list = (value: unknown): unknown[] => (Array.isArray(value) ? value : []);
const text = (value: unknown): string => (typeof value === "string" || typeof value === "number" ? String(value) : "");
const number = (value: unknown): number | null => (typeof value === "number" && Number.isFinite(value) ? value : null);

export interface RunEntry {
  id: string;
  name: string;
  status: string;
  startedAt: number;
  userId: string;
  metrics: Record<string, number>;
  params: Record<string, string>;
  tags: Record<string, string>;
}

function pairs(value: unknown): Record<string, string> {
  const found: Record<string, string> = {};
  for (const item of list(value)) {
    const pair = object(item);
    const key = text(pair.key);
    if (key) found[key] = text(pair.value);
  }
  return found;
}

export function mapRuns(value: unknown): RunEntry[] {
  return list(object(value).runs).flatMap((raw) => {
    const run = object(raw);
    const info = object(run.info);
    const data = object(run.data);
    const id = text(info.run_id);
    if (!id) return [];
    const metrics: Record<string, number> = {};
    for (const rawMetric of list(data.metrics)) {
      const metric = object(rawMetric);
      const key = text(metric.key);
      const value = number(metric.value);
      if (key && value !== null) metrics[key] = value;
    }
    return [{
      id,
      name: text(info.run_name) || id,
      status: text(info.status) || "UNKNOWN",
      startedAt: number(info.start_time) ?? 0,
      userId: text(info.user_id),
      metrics,
      params: pairs(data.params),
      tags: pairs(data.tags),
    }];
  });
}

export interface MetricPoint {
  step: number;
  value: number;
  timestamp: number;
}

export function mapMetricHistory(value: unknown): MetricPoint[] {
  return list(object(value).metrics).flatMap((raw) => {
    const metric = object(raw);
    const step = number(metric.step);
    const value = number(metric.value);
    const timestamp = number(metric.timestamp);
    return step === null || value === null || timestamp === null ? [] : [{ step, value, timestamp }];
  });
}

export interface ArtifactEntry {
  path: string;
  directory: boolean;
  size: number | null;
}

export function mapArtifacts(value: unknown): ArtifactEntry[] {
  return list(object(value).files).flatMap((raw) => {
    const file = object(raw);
    const path = text(file.path);
    if (!path) return [];
    return [{
      path,
      directory: file.is_dir === true,
      size: number(file.file_size),
    }];
  });
}

export interface TraceEntry {
  id: string;
}

export function mapTraces(value: unknown): TraceEntry[] {
  const found = new Set<string>();
  return list(object(value).traces).flatMap((raw) => {
    const trace = object(raw);
    const info = object(trace.trace_info);
    const id = text(trace.trace_id) || text(info.trace_id);
    if (!id || found.has(id)) return [];
    found.add(id);
    return [{ id }];
  });
}

export interface SpanNode {
  id: string;
  name: string;
  status: string;
  inputs: unknown;
  outputs: unknown;
  contentKept: boolean;
  children: SpanNode[];
}

export function mapSpanTree(value: unknown): SpanNode[] {
  const rawSpans = list(object(value).spans);
  const nodes = new Map<string, SpanNode>();
  const parents = new Map<string, string>();
  for (const raw of rawSpans) {
    const span = object(raw);
    const id = text(span.span_id) || text(span.id);
    if (!id || nodes.has(id)) continue;
    const attributes = object(span.attributes);
    const inputs = attributes["mlflow.spanInputs"] ?? span.inputs;
    const outputs = attributes["mlflow.spanOutputs"] ?? span.outputs;
    const hasInputs = inputs !== undefined && inputs !== null;
    const hasOutputs = outputs !== undefined && outputs !== null;
    nodes.set(id, {
      id,
      name: text(span.name) || id,
      status: text(object(span.status).status_code) || text(span.status),
      inputs,
      outputs,
      contentKept: hasInputs || hasOutputs,
      children: [],
    });
    parents.set(id, text(span.parent_id) || text(span.parent_span_id));
  }

  const roots: SpanNode[] = [];
  const attachedTo = new Map<string, string>();
  for (const [id, node] of nodes) {
    const parentId = parents.get(id) ?? "";
    let ancestor = parentId;
    let cycle = false;
    for (let count = 0; ancestor && count <= nodes.size; count += 1) {
      if (ancestor === id) {
        cycle = true;
        break;
      }
      ancestor = attachedTo.get(ancestor) ?? "";
    }
    const parent = nodes.get(parentId);
    if (parent && !cycle) {
      parent.children.push(node);
      attachedTo.set(id, parentId);
    } else {
      roots.push(node);
    }
  }
  return roots;
}

export interface RegistryAlias {
  alias: string;
  version: string;
}

export interface RegistryVersion {
  version: string;
  status: string;
  createdAt: number;
  template: string | null;
}

export interface RegistryDetails {
  aliases: RegistryAlias[];
  versions: RegistryVersion[];
}

function tagMap(value: unknown): Record<string, string> {
  if (!Array.isArray(value)) {
    const tags = object(value);
    return Object.fromEntries(Object.entries(tags).map(([key, val]) => [key, text(val)]));
  }
  return pairs(value);
}

export function mapRegistry(modelValue: unknown, versionValue: unknown, prompt: boolean): RegistryDetails {
  const registered = object(object(modelValue).registered_model);
  const aliases = list(registered.aliases).flatMap((raw) => {
    const alias = object(raw);
    const name = text(alias.alias);
    const version = text(alias.version);
    return name && version ? [{ alias: name, version }] : [];
  });
  const versions = list(object(versionValue).model_versions).flatMap((raw) => {
    const version = object(raw);
    const versionNumber = text(version.version);
    if (!versionNumber) return [];
    const tags = tagMap(version.tags);
    return [{
      version: versionNumber,
      status: text(version.status) || "Unknown",
      createdAt: number(version.creation_timestamp) ?? 0,
      template: prompt ? tags["mlflow.prompt.text"] ?? null : null,
    }];
  });
  return { aliases, versions };
}

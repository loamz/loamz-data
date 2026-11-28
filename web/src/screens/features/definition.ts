import type { FeatureDefinition, FeatureRow } from "@/api";

/** The kinds of value the server takes for an entity key and for a feature. */
export const KEY_TYPES = ["int64", "int32", "string"] as const;
export const FEATURE_TYPES = ["int64", "int32", "float64", "float32", "string", "bool"] as const;

/** A column of the chosen source table, with its Iceberg type. */
export interface SourceColumn {
  name: string;
  type: string;
}

/** The feature type an Iceberg column type becomes, or null when no feature can hold it. */
export function typeOf(iceberg: string): (typeof FEATURE_TYPES)[number] | null {
  const types: Record<string, (typeof FEATURE_TYPES)[number]> = { int: "int32", long: "int64", float: "float32", double: "float64", string: "string", boolean: "bool" };
  return types[iceberg] ?? null;
}

export const isTime = (iceberg: string): boolean => iceberg.startsWith("timestamp");
export const isKey = (iceberg: string): boolean => ["int", "long", "string"].includes(iceberg);

export interface Draft {
  source: string;
  timestamp: string;
  /** Key columns of the source, one per entity. */
  entities: { name: string; key: string }[];
  /** Feature columns of the source, each with an optional description. */
  features: { name: string; description: string }[];
  ttlHours: string;
  online: boolean;
  connection: string;
}

export const emptyDraft: Draft = { source: "", timestamp: "", entities: [{ name: "", key: "" }], features: [{ name: "", description: "" }], ttlHours: "", online: false, connection: "" };

export type Built = { ok: true; definition: FeatureDefinition } | { ok: false; error: string };

/** The definition the server saves: types come from the source's own columns. What the server refuses beyond this comes back in its words. */
export function buildDefinition(d: Draft, columns: SourceColumn[]): Built {
  const column = (name: string) => columns.find((c) => c.name === name);
  if (!d.source) return { ok: false, error: "Choose the source table." };
  if (!d.timestamp) return { ok: false, error: "Choose the column that says when each row was true." };
  const entities: FeatureDefinition["entities"] = [];
  for (const e of d.entities) {
    const type = typeOf(column(e.key)?.type ?? "");
    if (!e.key || !type) return { ok: false, error: "Choose a key column for each entity." };
    entities.push({ name: e.name.trim() || e.key.toLowerCase(), key: e.key, type });
  }
  const features: FeatureDefinition["features"] = [];
  for (const f of d.features) {
    const type = typeOf(column(f.name)?.type ?? "");
    if (!f.name || !type) return { ok: false, error: "Choose a column for each feature." };
    features.push({ name: f.name, type, description: f.description.trim() });
  }
  const ttl = d.ttlHours.trim() === "" ? null : Number(d.ttlHours);
  if (ttl !== null && (!Number.isInteger(ttl) || ttl < 1)) return { ok: false, error: "Time to live is a whole number of hours, or empty." };
  if (d.online && !d.connection) return { ok: false, error: "An online view needs a connection to keep its values in." };
  return { ok: true, definition: { entities, source: d.source, timestamp: d.timestamp, features, ttl_hours: ttl, online: d.online, connection: d.online ? d.connection : null } };
}

/** The keys a person typed for a preview: one value per entity key, numbers sent as numbers. */
export function previewKeys(def: FeatureDefinition, typed: Record<string, string>): { ok: true; row: FeatureRow } | { ok: false; error: string } {
  const row: FeatureRow = {};
  for (const e of def.entities) {
    const text = (typed[e.key] ?? "").trim();
    if (!text) return { ok: false, error: `Enter a value for ${e.key}.` };
    if (e.type === "string") {
      row[e.key] = text;
      continue;
    }
    const n = Number(text);
    if (!Number.isSafeInteger(n)) return { ok: false, error: `${e.key} is a whole number.` };
    row[e.key] = n;
  }
  return { ok: true, row };
}

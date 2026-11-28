import type { ServingDefinition } from "@/api";

/** The most environment entries one endpoint may have (the server refuses more). */
export const MAX_ENV = 8;

/** What a person types in the create and edit dialog; numbers stay text until they are checked. */
export interface Draft {
  model: string;
  pin: "version" | "alias";
  version: string;
  alias: string;
  /** A compute's name, or "" for any compute of the workspace. */
  compute: string;
  memoryGb: string;
  cpus: string;
  idleMinutes: string;
  minInstances: "0" | "1";
  /** Names of workspace secrets; each reaches the model as `LOAMZ_SECRET_<NAME>`. */
  secrets: string[];
  /** Feature views the model reads, set through the API: kept as they are when the dialog saves. */
  featureViews: string[];
}

export const emptyDraft: Draft = { model: "", pin: "version", version: "", alias: "", compute: "", memoryGb: "1", cpus: "1", idleMinutes: "15", minInstances: "0", secrets: [], featureViews: [] };

/** The variable a workspace secret is given as in the endpoint (the server accepts exactly this pairing). */
export const envName = (secret: string): string => `LOAMZ_SECRET_${secret.toUpperCase()}`;

export type Built = { ok: true; definition: ServingDefinition } | { ok: false; error: string };

const number = (text: string): number => (text.trim() === "" ? Number.NaN : Number(text));

/** Turns the dialog into what `POST /securables` (and `PUT`) take. Only what cannot be sent is refused here; the server's own rules (ranges, names) come back in its words. */
export function buildDefinition(d: Draft): Built {
  if (!d.model) return { ok: false, error: "Choose the registered model." };
  const pinned = d.pin === "version" ? d.version.trim() : d.alias.trim();
  if (!pinned) return { ok: false, error: d.pin === "version" ? "Enter the model version." : "Enter the model alias." };
  const memoryGb = number(d.memoryGb);
  const cpus = number(d.cpus);
  const idle = number(d.idleMinutes);
  if (!Number.isFinite(memoryGb) || !Number.isFinite(cpus) || !Number.isFinite(idle)) return { ok: false, error: "Memory, CPUs and idle minutes must be numbers." };
  const unique = [...new Set(d.secrets.filter(Boolean))];
  return {
    ok: true,
    definition: {
      model: d.model,
      ...(d.pin === "version" ? { version: pinned } : { alias: pinned }),
      compute: d.compute || null,
      memory_mb: Math.round(memoryGb * 1024),
      cpu_millis: Math.round(cpus * 1000),
      idle_minutes: Math.round(idle),
      min_instances: d.minInstances === "1" ? 1 : 0,
      env: Object.fromEntries(unique.map((name) => [envName(name), name])),
      ...(d.featureViews.length ? { feature_views: d.featureViews } : {}),
    },
  };
}

/** The dialog filled in from a saved definition, to edit it. */
export function toDraft(def: ServingDefinition): Draft {
  return {
    model: def.model,
    pin: def.alias != null ? "alias" : "version",
    version: def.version ?? "",
    alias: def.alias ?? "",
    compute: def.compute ?? "",
    memoryGb: String(def.memory_mb / 1024),
    cpus: String(def.cpu_millis / 1000),
    idleMinutes: String(def.idle_minutes),
    minInstances: def.min_instances === 1 ? "1" : "0",
    secrets: Object.values(def.env),
    featureViews: def.feature_views ?? [],
  };
}

/** "v3" or "@champion": how a saved model reference is written in a list. */
export const pinLabel = (def: Pick<ServingDefinition, "version" | "alias">): string => (def.alias != null ? `@${def.alias}` : `v${def.version ?? "?"}`);

type Json = Record<string, unknown>;

const object = (value: unknown): Json => (value && typeof value === "object" && !Array.isArray(value) ? value as Json : {});
const list = (value: unknown): unknown[] => (Array.isArray(value) ? value : []);
const text = (value: unknown): string => (typeof value === "string" || typeof value === "number" ? String(value) : "");
const number = (value: unknown): number | null => (typeof value === "number" && Number.isFinite(value) ? value : null);

function pairs(value: unknown): Record<string, string> {
  const found: Record<string, string> = {};
  for (const item of list(value)) {
    const pair = object(item);
    const key = text(pair.key);
    if (key) found[key] = text(pair.value);
  }
  return found;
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

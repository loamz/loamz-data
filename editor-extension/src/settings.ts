// The person's choices for this workspace folder, kept in `.loamz/settings.json` beside their code: which compute is attached, where output
// goes, and which folders are code volumes (so a file in one runs in place and can import its neighbours). Pure: the file system is passed in.

export const SETTINGS_DIR = ".loamz";
export const SETTINGS_FILE = ".loamz/settings.json";

export interface CodeVolume {
  /** Folder under the workspace root, such as `Shared`. */
  path: string;
  /** The id of the volume it mirrors. */
  volume: string;
}

export interface LoamzSettings {
  /** The attached compute: id and the name it had when picked. */
  compute?: string;
  computeName?: string;
  /** Where a Python file that is not in a code volume leaves its output. */
  outputVolume?: string;
  codeVolumes?: CodeVolume[];
}

const isString = (v: unknown): v is string => typeof v === "string" && v.length > 0;

/** Reads the file's text tolerantly: damaged or unexpected content is dropped, never thrown. */
export function parseSettings(text: string | undefined): LoamzSettings {
  if (!text) return {};
  let raw: unknown;
  try {
    raw = JSON.parse(text);
  } catch {
    return {};
  }
  if (typeof raw !== "object" || raw === null || Array.isArray(raw)) return {};
  const o = raw as Record<string, unknown>;
  const out: LoamzSettings = {};
  if (isString(o.compute)) out.compute = o.compute;
  if (isString(o.computeName)) out.computeName = o.computeName;
  if (isString(o.outputVolume)) out.outputVolume = o.outputVolume;
  if (Array.isArray(o.codeVolumes)) {
    const vols = o.codeVolumes
      .filter((v): v is Record<string, unknown> => typeof v === "object" && v !== null)
      .filter((v) => isString(v.path) && isString(v.volume))
      .map((v) => ({ path: normalise(v.path as string), volume: v.volume as string }));
    if (vols.length) out.codeVolumes = vols;
  }
  return out;
}

/** Stable text for the file: fixed key order, two spaces, a final newline. */
export function serializeSettings(s: LoamzSettings): string {
  const ordered: LoamzSettings = {};
  if (s.compute) ordered.compute = s.compute;
  if (s.computeName) ordered.computeName = s.computeName;
  if (s.outputVolume) ordered.outputVolume = s.outputVolume;
  if (s.codeVolumes?.length) ordered.codeVolumes = s.codeVolumes.map((v) => ({ path: v.path, volume: v.volume }));
  return `${JSON.stringify(ordered, null, 2)}\n`;
}

/** What the extension needs from a file system: text in, text out, nothing when the file is not there. */
export interface TextFiles {
  read(path: string): Promise<string | undefined>;
  write(path: string, text: string): Promise<void>;
}

export async function readSettings(files: TextFiles): Promise<LoamzSettings> {
  return parseSettings(await files.read(SETTINGS_FILE));
}

/** Changes some of the settings and keeps the rest. A key set to `undefined` is removed. */
export async function writeSettings(files: TextFiles, patch: Partial<Record<keyof LoamzSettings, unknown>>): Promise<LoamzSettings> {
  const merged: Record<string, unknown> = { ...(await readSettings(files)) };
  for (const [k, v] of Object.entries(patch)) {
    if (v === undefined) delete merged[k];
    else merged[k] = v;
  }
  const next = parseSettings(JSON.stringify(merged));
  await files.write(SETTINGS_FILE, serializeSettings(next));
  return next;
}

/** `a//b/`, `./a/b` and `a\b` all become `a/b`. */
export function normalise(p: string): string {
  return p
    .replace(/\\/g, "/")
    .split("/")
    .filter((s) => s && s !== ".")
    .join("/");
}

/** If the file (relative to the workspace root) is inside a code volume, the volume and the path inside it. The longest matching folder
 * wins; a path that climbs out with `..` matches nothing. */
export function volumeForFile(s: LoamzSettings, relPath: string): { volume: string; path: string } | undefined {
  const rel = normalise(relPath);
  if (rel.split("/").includes("..")) return undefined;
  let best: CodeVolume | undefined;
  for (const v of s.codeVolumes ?? []) {
    const base = normalise(v.path);
    const inside = base === "" || rel === base || rel.startsWith(`${base}/`);
    if (inside && rel !== base && (!best || base.length > normalise(best.path).length)) best = v;
  }
  if (!best) return undefined;
  const base = normalise(best.path);
  return { volume: best.volume, path: base ? rel.slice(base.length + 1) : rel };
}

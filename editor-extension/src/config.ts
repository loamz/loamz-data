// Where the server is and who the editor is. From the editor's environment (LOAMZ_*), with VS Code settings able to override each. Pure.

export interface Config {
  /** Server address without a trailing slash. */
  baseUrl: string;
  workspace: string;
  /** The file that holds the editor's token; read again for every request. */
  tokenFile: string;
  /** The console of this workspace, for Open in Console. */
  consoleUrl: string;
  rowLimit: number;
}

export interface Overrides {
  url?: string;
  workspace?: string;
  tokenFile?: string;
  consoleUrl?: string;
  rowLimit?: number;
}

export type ConfigResult = { ok: true; config: Config } | { ok: false; problem: string };

const clean = (s: string | undefined): string => (s ?? "").trim();

/** Joins the editor's environment and the person's settings: a setting wins when it is not empty. */
export function resolveConfig(env: Record<string, string | undefined>, settings: Overrides = {}): ConfigResult {
  const url = clean(settings.url) || clean(env.LOAMZ_URL);
  const workspace = clean(settings.workspace) || clean(env.LOAMZ_WORKSPACE);
  const tokenFile = clean(settings.tokenFile) || clean(env.LOAMZ_TOKEN_FILE);
  if (!url) return { ok: false, problem: "The server address is not set (LOAMZ_URL or the setting loamz.url)." };
  if (!workspace) return { ok: false, problem: "The workspace is not set (LOAMZ_WORKSPACE or the setting loamz.workspace)." };
  if (!tokenFile) return { ok: false, problem: "The token file is not set (LOAMZ_TOKEN_FILE or the setting loamz.tokenFile)." };
  let parsed: URL;
  try {
    parsed = new URL(url);
  } catch {
    return { ok: false, problem: `The server address "${url}" is not a web address.` };
  }
  if (parsed.protocol !== "http:" && parsed.protocol !== "https:") return { ok: false, problem: "The server address must start with http:// or https://." };
  const baseUrl = url.replace(/\/+$/, "");
  const consoleUrl = (clean(settings.consoleUrl) || clean(env.LOAMZ_CONSOLE_URL) || baseUrl).replace(/\/+$/, "");
  const limit = settings.rowLimit;
  const rowLimit = typeof limit === "number" && Number.isFinite(limit) ? Math.min(100_000, Math.max(1, Math.floor(limit))) : 1000;
  return { ok: true, config: { baseUrl, workspace, tokenFile, consoleUrl, rowLimit } };
}

/** The console address of one run. */
export const runUrl = (c: Pick<Config, "consoleUrl">, runId: string): string => `${c.consoleUrl}/runs/${encodeURIComponent(runId)}`;

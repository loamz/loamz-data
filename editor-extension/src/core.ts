// What every part of the extension shares: the configuration, the client, whether the editor is signed in, the output channel, the person's
// settings file, and one place that turns an error into a message.

import { promises as fsp } from "node:fs";
import * as vscode from "vscode";
import { ApiError, AuthError, LoamzClient } from "./client";
import { resolveConfig, type Config } from "./config";
import { readSettings, writeSettings, SETTINGS_DIR, SETTINGS_FILE, type LoamzSettings, type TextFiles } from "./settings";

export class Core implements vscode.Disposable {
  readonly channel = vscode.window.createOutputChannel("Loamz");
  private readonly authEmitter = new vscode.EventEmitter<boolean>();
  private readonly settingsEmitter = new vscode.EventEmitter<void>();
  /** Fires with false when the token is missing or refused, and with true on the next good answer. */
  readonly onDidChangeAuth = this.authEmitter.event;
  readonly onDidChangeSettings = this.settingsEmitter.event;
  private signedIn = true;
  private lastAuthMessage = 0;
  private cached: LoamzSettings = {};
  private clientNow: LoamzClient | undefined;
  private configNow: Config | undefined;
  private problemNow: string | undefined;
  private readonly watchers: vscode.Disposable[] = [];

  constructor() {
    this.reload();
    this.watchers.push(vscode.workspace.onDidChangeConfiguration((e) => e.affectsConfiguration("loamz") && this.reload()));
    void this.refreshSettings();
    const folder = vscode.workspace.workspaceFolders?.[0];
    if (folder) {
      const watcher = vscode.workspace.createFileSystemWatcher(new vscode.RelativePattern(folder, SETTINGS_FILE));
      const again = () => void this.refreshSettings();
      this.watchers.push(watcher, watcher.onDidChange(again), watcher.onDidCreate(again), watcher.onDidDelete(again));
    }
  }

  dispose(): void {
    this.watchers.forEach((w) => w.dispose());
    this.channel.dispose();
  }

  /** Reads the configuration again (the editor's environment, then the person's settings). */
  reload(): void {
    const c = vscode.workspace.getConfiguration("loamz");
    const str = (k: string) => c.get<string>(k) || undefined;
    const r = resolveConfig(process.env, { url: str("url"), workspace: str("workspace"), tokenFile: str("tokenFile"), consoleUrl: str("consoleUrl"), rowLimit: c.get<number>("rowLimit") });
    if (r.ok) {
      this.configNow = r.config;
      this.problemNow = undefined;
      this.clientNow = new LoamzClient({ baseUrl: r.config.baseUrl, workspace: r.config.workspace }, { readToken: () => this.readToken(r.config.tokenFile) });
    } else {
      this.configNow = undefined;
      this.clientNow = undefined;
      this.problemNow = r.problem;
    }
    this.authEmitter.fire(this.signedIn);
  }

  get config(): Config | undefined {
    return this.configNow;
  }
  get problem(): string | undefined {
    return this.problemNow;
  }
  get isSignedIn(): boolean {
    return this.signedIn;
  }
  get settings(): LoamzSettings {
    return this.cached;
  }

  /** The token, read from its file every time: the editor's manager rewrites the file when it renews the token. Never logged. */
  private async readToken(file: string): Promise<string | undefined> {
    try {
      return (await fsp.readFile(file, "utf8")).trim() || undefined;
    } catch {
      return undefined;
    }
  }

  /** Runs one call; remembers whether the editor is signed in. */
  async call<T>(fn: (c: LoamzClient) => Promise<T>): Promise<T> {
    const client = this.clientNow;
    if (!client) throw new ApiError(0, this.problemNow ?? "The Loamz extension is not set up.");
    try {
      const out = await fn(client);
      if (!this.signedIn) {
        this.signedIn = true;
        this.authEmitter.fire(true);
      }
      return out;
    } catch (e) {
      if (e instanceof AuthError && this.signedIn) {
        this.signedIn = false;
        this.authEmitter.fire(false);
      }
      throw e;
    }
  }

  /** Says what went wrong in words. A lost sign-in is shown at most once a minute, whatever asked. */
  report(e: unknown, what?: string): void {
    const text = e instanceof Error ? e.message : String(e);
    this.channel.appendLine(`${new Date().toISOString()} ${what ? `${what}: ` : ""}${text}`);
    if (e instanceof AuthError) {
      if (Date.now() - this.lastAuthMessage < 60_000) return;
      this.lastAuthMessage = Date.now();
    }
    void vscode.window.showErrorMessage(`Loamz: ${text}`);
  }

  // The settings file, `.loamz/settings.json` in the first workspace folder.
  private get root(): vscode.Uri | undefined {
    return vscode.workspace.workspaceFolders?.[0]?.uri;
  }

  private get files(): TextFiles | undefined {
    const root = this.root;
    if (!root) return undefined;
    return {
      read: async (p) => {
        try {
          return new TextDecoder().decode(await vscode.workspace.fs.readFile(vscode.Uri.joinPath(root, p)));
        } catch {
          return undefined;
        }
      },
      write: async (p, text) => {
        await vscode.workspace.fs.createDirectory(vscode.Uri.joinPath(root, SETTINGS_DIR));
        await vscode.workspace.fs.writeFile(vscode.Uri.joinPath(root, p), new TextEncoder().encode(text));
      },
    };
  }

  async refreshSettings(): Promise<void> {
    const files = this.files;
    this.cached = files ? await readSettings(files) : this.cached;
    this.settingsEmitter.fire();
  }

  /** Changes some settings (a key set to undefined is removed) and tells everyone who listens. */
  async updateSettings(patch: Partial<Record<keyof LoamzSettings, unknown>>): Promise<void> {
    const files = this.files;
    if (!files) {
      void vscode.window.showWarningMessage("Loamz: open a folder first, so the choice can be kept in .loamz/settings.json.");
      return;
    }
    this.cached = await writeSettings(files, patch);
    this.settingsEmitter.fire();
  }

  /** The workspace-relative path of a document, with forward slashes. */
  relativePath(uri: vscode.Uri): string {
    return vscode.workspace.asRelativePath(uri, false).replace(/\\/g, "/");
  }
}

// The Runs view: recent statements and jobs with their state, and what can be done with each (open in the console, cancel, show output).

import * as vscode from "vscode";
import { runUrl } from "./config";
import type { Core } from "./core";
import { RUN_SCHEME } from "./runFile";
import { ageText, formatRunOutput, isRunning, runIcon, stateWords, type Run } from "./model";

export class RunItem extends vscode.TreeItem {
  constructor(readonly run: Run) {
    super(run.title || run.id, vscode.TreeItemCollapsibleState.None);
    const icon = runIcon(run.state);
    this.iconPath = new vscode.ThemeIcon(icon.icon, new vscode.ThemeColor(icon.color));
    this.description = `${stateWords[run.state]} · ${ageText(run.created_ms, Date.now())}`;
    this.contextValue = isRunning(run) ? "running" : "run";
    this.tooltip = `${run.kind === "sql" ? "SQL statement" : "Job"} · ${stateWords[run.state]}${run.error ? `\n${run.error}` : ""}`;
    this.command = { command: "loamz.showRunOutput", title: "Show Output", arguments: [this] };
  }
}

/** The command arguments of a tree item: the item itself, or nothing when run from the palette. */
const runOf = (arg: unknown): Run | undefined => (arg instanceof RunItem ? arg.run : undefined);

export class RunsView implements vscode.TreeDataProvider<RunItem>, vscode.TextDocumentContentProvider, vscode.Disposable {
  private readonly changed = new vscode.EventEmitter<RunItem | undefined>();
  readonly onDidChangeTreeData = this.changed.event;
  private readonly docs = new vscode.EventEmitter<vscode.Uri>();
  readonly onDidChange = this.docs.event;
  private runs: Run[] = [];
  private loaded = false;
  private timer: ReturnType<typeof setTimeout> | undefined;
  private visible = false;
  private readonly subs: vscode.Disposable[] = [];
  private readonly view: vscode.TreeView<RunItem>;

  constructor(private readonly core: Core) {
    this.view = vscode.window.createTreeView("loamz.runs", { treeDataProvider: this });
    this.subs.push(
      this.view,
      this.view.onDidChangeVisibility((e) => {
        this.visible = e.visible;
        if (e.visible) void this.refresh();
      }),
      vscode.workspace.registerTextDocumentContentProvider(RUN_SCHEME, this),
      vscode.commands.registerCommand("loamz.refreshRuns", () => this.refresh()),
      vscode.commands.registerCommand("loamz.openRunInConsole", (arg: unknown) => this.openInConsole(runOf(arg))),
      vscode.commands.registerCommand("loamz.cancelRun", (arg: unknown) => this.cancel(runOf(arg))),
      vscode.commands.registerCommand("loamz.showRunOutput", (arg: unknown) => this.showOutput(runOf(arg))),
    );
  }

  dispose(): void {
    if (this.timer) clearTimeout(this.timer);
    this.subs.forEach((s) => s.dispose());
  }

  getTreeItem(e: RunItem): vscode.TreeItem {
    return e;
  }

  getChildren(): RunItem[] {
    if (!this.loaded) void this.refresh();
    return this.runs.map((r) => new RunItem(r));
  }

  async refresh(): Promise<void> {
    if (this.timer) clearTimeout(this.timer);
    try {
      this.runs = await this.core.call((c) => c.runs({ limit: 30 }));
      this.loaded = true;
      this.changed.fire(undefined);
    } catch (e) {
      this.loaded = true;
      if (this.visible) this.core.report(e, "listing runs");
    }
    // quickly while something runs, slowly otherwise, and not at all when the view is hidden
    const next = this.runs.some(isRunning) ? 4_000 : 30_000;
    if (this.visible) this.timer = setTimeout(() => void this.refresh(), next);
  }

  /** Shows a run's output in a read-only document. */
  async showOutput(run: Run | undefined, fallbackId?: string): Promise<void> {
    const id = run?.id ?? fallbackId;
    if (!id) return;
    const uri = vscode.Uri.parse(`${RUN_SCHEME}:/${encodeURIComponent(id)}.txt`);
    this.docs.fire(uri);
    await vscode.window.showTextDocument(await vscode.workspace.openTextDocument(uri), { preview: true });
  }

  /** The text of a run's output document, fetched when it is opened. */
  async provideTextDocumentContent(uri: vscode.Uri): Promise<string> {
    const id = decodeURIComponent(uri.path.replace(/^\//, "").replace(/\.txt$/, ""));
    try {
      return formatRunOutput(await this.core.call((c) => c.run(id)));
    } catch (e) {
      return `Could not read this run: ${e instanceof Error ? e.message : String(e)}\n`;
    }
  }

  private async openInConsole(run: Run | undefined): Promise<void> {
    if (!run || !this.core.config) return;
    await vscode.env.openExternal(vscode.Uri.parse(runUrl(this.core.config, run.id)));
  }

  private async cancel(run: Run | undefined): Promise<void> {
    if (!run) return;
    try {
      await this.core.call((c) => c.cancelRun(run.id));
      await this.refresh();
    } catch (e) {
      this.core.report(e, "cancelling a run");
    }
  }
}

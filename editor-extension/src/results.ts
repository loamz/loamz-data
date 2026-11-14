// The Results panel: the rows of the last statement in a grid (sortable, copy, export as CSV), or its error in plain words.

import { randomBytes } from "node:crypto";
import * as vscode from "vscode";
import { toCsv, toTsv } from "./csv";
import type { ResultSet } from "./model";
import { resultsHtml } from "./resultsHtml";

export interface Shown {
  title: string;
  meta?: string;
  result?: ResultSet | null;
  error?: string;
}

interface FromWebview {
  type: "ready" | "copy" | "export";
  order?: number[];
}

export class ResultsView implements vscode.WebviewViewProvider {
  static readonly viewType = "loamz.results";
  private view: vscode.WebviewView | undefined;
  private last: Shown | undefined;

  resolveWebviewView(view: vscode.WebviewView): void {
    this.view = view;
    view.webview.options = { enableScripts: true };
    view.webview.html = resultsHtml(randomBytes(16).toString("base64"), view.webview.cspSource);
    view.webview.onDidReceiveMessage((m: FromWebview) => void this.onMessage(m));
    view.onDidDispose(() => {
      if (this.view === view) this.view = undefined;
    });
  }

  /** Shows a result, bringing the panel up. */
  async show(shown: Shown): Promise<void> {
    this.last = shown;
    if (!this.view) await vscode.commands.executeCommand(`${ResultsView.viewType}.focus`);
    else this.view.show(true);
    this.post();
  }

  private post(): void {
    if (this.view && this.last) void this.view.webview.postMessage({ type: "result", shown: this.last });
  }

  /** The rows in the order the grid shows them. */
  private ordered(order: number[] | undefined): { columns: { name: string }[]; rows: unknown[][] } | undefined {
    const r = this.last?.result;
    if (!r) return undefined;
    const idx = order?.length === r.rows.length ? order : r.rows.map((_, i) => i);
    return { columns: r.columns, rows: idx.map((i) => r.rows[i] ?? []) };
  }

  private async onMessage(m: FromWebview): Promise<void> {
    if (m.type === "ready") return this.post();
    const data = this.ordered(m.order);
    if (!data) return;
    if (m.type === "copy") {
      await vscode.env.clipboard.writeText(toTsv(data.columns, data.rows));
      void vscode.window.setStatusBarMessage(`Copied ${data.rows.length} rows`, 3000);
    } else if (m.type === "export") {
      const folder = vscode.workspace.workspaceFolders?.[0]?.uri;
      const target = await vscode.window.showSaveDialog({ defaultUri: folder ? vscode.Uri.joinPath(folder, "results.csv") : undefined, filters: { CSV: ["csv"] }, title: "Export rows as CSV" });
      if (!target) return;
      await vscode.workspace.fs.writeFile(target, new TextEncoder().encode(toCsv(data.columns, data.rows)));
      void vscode.window.showInformationMessage(`Exported ${data.rows.length} rows to ${vscode.workspace.asRelativePath(target)}`);
    }
  }
}

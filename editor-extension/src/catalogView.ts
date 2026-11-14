// The Catalog view: catalogs, schemas, tables (with their columns) and volumes, and what can be done with a name (insert it, copy it, preview
// the rows). A search finds a table by words.

import * as vscode from "vscode";
import type { ComputeAttach } from "./computeAttach";
import type { Core } from "./core";
import { fullName, quoteName, type Kind, type SearchHit } from "./model";
import type { ResultsView } from "./results";
import { runAndShow } from "./runSql";

type NodeKind = "catalog" | "schema" | "table" | "view" | "volume" | "column";

export class CatalogNode extends vscode.TreeItem {
  constructor(
    readonly kind: NodeKind,
    readonly sid: string,
    /** `[catalog]`, `[catalog, schema]`, `[catalog, schema, table]` or with a column last. */
    readonly parts: string[],
    detail?: string,
  ) {
    super(parts[parts.length - 1] ?? "", kind === "catalog" || kind === "schema" || kind === "table" ? vscode.TreeItemCollapsibleState.Collapsed : vscode.TreeItemCollapsibleState.None);
    this.contextValue = kind;
    this.iconPath = new vscode.ThemeIcon({ catalog: "database", schema: "symbol-namespace", table: "table", view: "eye", volume: "file-directory", column: "symbol-field" }[kind]);
    if (detail) this.description = detail;
    this.tooltip = kind === "column" ? `${fullName(parts)}${detail ? `: ${detail}` : ""}` : fullName(parts);
  }
}

/** The text to insert for a node: a column by its own name, anything else by its full name. */
export const insertText = (n: CatalogNode): string => (n.kind === "column" ? quoteName([n.parts[n.parts.length - 1] ?? ""]) : quoteName(n.parts));

export class CatalogView implements vscode.TreeDataProvider<CatalogNode>, vscode.Disposable {
  private readonly changed = new vscode.EventEmitter<CatalogNode | undefined>();
  readonly onDidChangeTreeData = this.changed.event;
  private readonly subs: vscode.Disposable[] = [];

  constructor(
    private readonly core: Core,
    private readonly attach: ComputeAttach,
    private readonly results: ResultsView,
    private readonly clearCache: () => void,
  ) {
    this.subs.push(
      vscode.window.createTreeView("loamz.catalog", { treeDataProvider: this }),
      vscode.commands.registerCommand("loamz.refreshCatalog", () => this.refresh()),
      vscode.commands.registerCommand("loamz.insertName", (n: unknown) => this.insert(n)),
      vscode.commands.registerCommand("loamz.copyName", (n: unknown) => this.copy(n)),
      vscode.commands.registerCommand("loamz.previewRows", (n: unknown) => this.preview(n)),
      vscode.commands.registerCommand("loamz.searchCatalog", () => this.search()),
    );
  }

  dispose(): void {
    this.subs.forEach((s) => s.dispose());
  }

  refresh(): void {
    this.clearCache();
    this.changed.fire(undefined);
  }

  getTreeItem(n: CatalogNode): vscode.TreeItem {
    return n;
  }

  async getChildren(parent?: CatalogNode): Promise<CatalogNode[]> {
    try {
      if (!parent) return (await this.core.call((c) => c.list(""))).filter((s) => s.kind === "catalog").map((s) => new CatalogNode("catalog", s.id, [s.name]));
      if (parent.kind === "catalog" || parent.kind === "schema") {
        const children = await this.core.call((c) => c.list(parent.sid));
        const want: Kind[] = parent.kind === "catalog" ? ["schema"] : ["table", "view", "volume"];
        return children.filter((s) => want.includes(s.kind)).map((s) => new CatalogNode(s.kind as NodeKind, s.id, [...parent.parts, s.name]));
      }
      if (parent.kind === "table") {
        return (await this.core.call((c) => c.tableColumns(parent.sid))).map((col) => new CatalogNode("column", parent.sid, [...parent.parts, col.name], col.type));
      }
    } catch (e) {
      this.core.report(e, "reading the catalog");
    }
    return [];
  }

  private nodeOf(arg: unknown): CatalogNode | undefined {
    return arg instanceof CatalogNode ? arg : undefined;
  }

  private async insert(arg: unknown): Promise<void> {
    const n = this.nodeOf(arg);
    if (!n) return;
    await this.insertText(insertText(n));
  }

  private async insertText(text: string): Promise<void> {
    const editor = vscode.window.activeTextEditor;
    if (!editor) {
      await vscode.env.clipboard.writeText(text);
      void vscode.window.showInformationMessage(`Loamz: no editor is open, so ${text} was copied.`);
      return;
    }
    await editor.edit((b) => editor.selections.forEach((s) => b.replace(s, text)));
  }

  private async copy(arg: unknown): Promise<void> {
    const n = this.nodeOf(arg);
    if (n) await vscode.env.clipboard.writeText(fullName(n.parts));
  }

  private async preview(arg: unknown): Promise<void> {
    const n = this.nodeOf(arg);
    if (!n || (n.kind !== "table" && n.kind !== "view")) return;
    await this.previewName(n.parts);
  }

  private async previewName(parts: string[]): Promise<void> {
    await runAndShow(this.core, this.attach, this.results, `SELECT * FROM ${quoteName(parts)} LIMIT 100`, `Preview of ${fullName(parts)}`);
  }

  /** Finds a table, view or volume by words, then asks what to do with it. */
  private async search(): Promise<void> {
    const q = await vscode.window.showInputBox({ title: "Search the catalog", prompt: "A word from a name, description, tag or owner", placeHolder: "trips" });
    if (!q?.trim()) return;
    let hits: SearchHit[];
    try {
      hits = (await this.core.call((c) => c.search(q.trim()))).filter((h) => h.kind === "table" || h.kind === "view" || h.kind === "volume");
    } catch (e) {
      this.core.report(e, "searching the catalog");
      return;
    }
    if (!hits.length) {
      void vscode.window.showInformationMessage(`Loamz: nothing in the catalog matches "${q}".`);
      return;
    }
    const hit = await vscode.window.showQuickPick(
      hits.map((h) => ({ label: h.path, description: h.kind, detail: h.description ?? undefined, hit: h })),
      { title: `Catalog: ${q}`, matchOnDescription: true },
    );
    if (!hit) return;
    const parts = hit.hit.path.split(".");
    const actions = ["Insert name", "Copy name", ...(hit.hit.kind === "volume" ? [] : ["Preview rows"])];
    const action = await vscode.window.showQuickPick(actions, { title: hit.hit.path });
    if (action === "Insert name") await this.insertText(quoteName(parts));
    else if (action === "Copy name") await vscode.env.clipboard.writeText(hit.hit.path);
    else if (action === "Preview rows") await this.previewName(parts);
  }
}

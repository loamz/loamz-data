// SQL completion that knows the catalog: type `nyc.` and get the schemas, `nyc.main.` the tables, `t.` the columns of the table `t` stands for.

import * as vscode from "vscode";
import { CatalogCache, type Named } from "./catalogCache";
import type { Core } from "./core";
import { contextAt } from "./sqlContext";

const KIND: Record<Named["kind"], vscode.CompletionItemKind> = {
  catalog: vscode.CompletionItemKind.Module,
  schema: vscode.CompletionItemKind.Folder,
  table: vscode.CompletionItemKind.Struct,
  view: vscode.CompletionItemKind.Interface,
  volume: vscode.CompletionItemKind.File,
  column: vscode.CompletionItemKind.Field,
  experiment: vscode.CompletionItemKind.Text,
  model: vscode.CompletionItemKind.Text,
  prompt: vscode.CompletionItemKind.Text,
  function: vscode.CompletionItemKind.Function,
};

export function makeCatalogCache(core: Core): CatalogCache {
  return new CatalogCache({
    list: (parent) => core.call((c) => c.list(parent)),
    columns: (id) => core.call((c) => c.tableColumns(id)),
    now: () => Date.now(),
  });
}

export function registerCompletion(core: Core, cache: CatalogCache): vscode.Disposable {
  const provider: vscode.CompletionItemProvider = {
    async provideCompletionItems(doc, pos, token) {
      if (core.problem || !core.isSignedIn) return undefined;
      const ctx = contextAt(doc.getText(), doc.offsetAt(pos));
      if (!ctx) return undefined;
      let names: Named[];
      try {
        names = await cache.namesFor(ctx);
      } catch {
        return undefined; // a lost sign-in or a down server is shown by the status bar, not by every keystroke
      }
      if (token.isCancellationRequested) return undefined;
      const range = new vscode.Range(pos.translate(0, -ctx.prefix.length), pos);
      return names.slice(0, 200).map((n, i) => {
        const item = new vscode.CompletionItem(n.name, KIND[n.kind]);
        item.range = range;
        item.detail = n.detail ?? n.kind;
        item.sortText = String(i).padStart(4, "0");
        // after a catalog or a schema, offer the next part straight away
        if (n.kind === "catalog" || n.kind === "schema") {
          item.insertText = `${n.name}.`;
          item.command = { command: "editor.action.triggerSuggest", title: "Next part" };
        }
        return item;
      });
    },
  };
  return vscode.languages.registerCompletionItemProvider({ language: "sql" }, provider, ".");
}

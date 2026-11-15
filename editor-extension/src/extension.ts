// Loamz for the editor: attach compute, run SQL and Python files on it, browse the catalog, see runs, SQL notebooks, SQL completion.

import * as vscode from "vscode";
import { LoamzAccount } from "./account";
import { GitAccounts } from "./gitAccount";
import { CatalogView } from "./catalogView";
import { ComputeAttach } from "./computeAttach";
import { makeCatalogCache, registerCompletion } from "./completion";
import { Core } from "./core";
import { ResultsView } from "./results";
import { registerRunFile, selectOutputVolume } from "./runFile";
import { registerRunSql } from "./runSql";
import { RunsView } from "./runsView";
import { SqlNotebooks } from "./notebook";
import { KernelManager } from "./kernels";

export function activate(context: vscode.ExtensionContext): void {
  const core = new Core();
  const attach = new ComputeAttach(core, context);
  const kernels = new KernelManager(core, attach, context);
  const results = new ResultsView();
  const runs = new RunsView(core);
  const cache = makeCatalogCache(core);
  const catalog = new CatalogView(core, attach, results, () => cache.clear());

  context.subscriptions.push(
    core,
    new LoamzAccount(core),
    new GitAccounts(core),
    attach,
    kernels,
    runs,
    catalog,
    new SqlNotebooks(core, attach),
    vscode.window.registerWebviewViewProvider(ResultsView.viewType, results, { webviewOptions: { retainContextWhenHidden: true } }),
    registerRunSql(core, attach, results),
    registerRunFile(core, attach, (run) => runs.showOutput(run)),
    registerCompletion(core, cache),
    // the token file shows up a moment after the editor starts: once the editor is signed in, the panels look again
    core.onDidChangeAuth((signedIn) => {
      if (signedIn) {
        catalog.refresh();
        void runs.refresh();
        void attach.refreshStatus();
        void kernels.sync();
      }
    }),
    vscode.commands.registerCommand("loamz.selectCompute", () => attach.select()),
    vscode.commands.registerCommand("loamz.startCompute", () => attach.start()),
    vscode.commands.registerCommand("loamz.selectOutputVolume", () => selectOutputVolume(core)),
    // a change of the server, workspace or token file in the settings starts everything over
    vscode.workspace.onDidChangeConfiguration((e) => {
      if (e.affectsConfiguration("loamz")) {
        cache.clear();
        catalog.refresh();
        void runs.refresh();
        void attach.refreshStatus();
        void kernels.sync();
      }
    }),
  );

  if (core.problem) core.channel.appendLine(`Not connected: ${core.problem}`);
}

export function deactivate(): void {
  /* everything is disposed through the context */
}

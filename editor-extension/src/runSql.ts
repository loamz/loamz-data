// Run SQL: the selection, or the statement the cursor is in, on the attached compute; the rows go to the Results panel.

import * as vscode from "vscode";
import type { ComputeAttach } from "./computeAttach";
import type { Core } from "./core";
import { executeSql } from "./exec";
import { failureText, span, type Run } from "./model";
import type { ResultsView } from "./results";
import { statementAt, statements } from "./sqlContext";

/** Runs one statement with a cancellable progress message and shows the answer. */
export async function runAndShow(core: Core, attach: ComputeAttach, results: ResultsView, sql: string, title: string): Promise<Run | undefined> {
  return vscode.window.withProgress({ location: vscode.ProgressLocation.Notification, title: "Loamz: running SQL…", cancellable: true }, async (_p, token) => {
    const done = await executeSql(core, attach, sql, token);
    if (!done) return undefined;
    const { run, compute } = done;
    const why = failureText(run);
    const meta = `${compute.name}${run.run_ms !== undefined && run.run_ms >= 0 ? ` · ${span(run.run_ms)}` : ""}${run.result ? ` · ${run.result.rows.length} row${run.result.rows.length === 1 ? "" : "s"}${run.result.truncated ? " (row limit)" : ""}` : ""}`;
    await results.show({ title, meta, result: run.state === "succeeded" ? run.result : undefined, error: why });
    return run;
  });
}

const oneLine = (s: string) => s.replace(/\s+/g, " ").trim().slice(0, 80);

export function registerRunSql(core: Core, attach: ComputeAttach, results: ResultsView): vscode.Disposable {
  return vscode.commands.registerCommand("loamz.runSql", async (target?: vscode.Uri) => {
    let doc: vscode.TextDocument | undefined;
    let editor = vscode.window.activeTextEditor;
    if (target && target.toString() !== editor?.document.uri.toString()) {
      doc = await vscode.workspace.openTextDocument(target);
      editor = undefined;
    } else doc = editor?.document;
    if (!doc) {
      void vscode.window.showInformationMessage("Loamz: open a .sql file first.");
      return;
    }
    let text: string | undefined;
    if (editor && !editor.selection.isEmpty) text = doc.getText(editor.selection).trim();
    else if (editor) text = statementAt(doc.getText(), doc.offsetAt(editor.selection.active))?.text;
    else {
      // a file chosen in the Explorer: run it only when it is one statement
      const all = statements(doc.getText());
      if (all.length > 1) {
        await vscode.window.showTextDocument(doc);
        void vscode.window.showInformationMessage("Loamz: this file has several statements. Put the cursor in one and run it.");
        return;
      }
      text = all[0]?.text;
    }
    if (!text) {
      void vscode.window.showInformationMessage("Loamz: there is no SQL to run here.");
      return;
    }
    await runAndShow(core, attach, results, text.replace(/;\s*$/, ""), oneLine(text));
  });
}

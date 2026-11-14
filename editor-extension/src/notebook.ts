// SQL notebooks on Loamz compute. The kernel picker (top right of a notebook) lists each compute as "Loamz: <name>"; picking one attaches the
// notebook to it, and its SQL cells run there and show a table. Python cells are not handled here. Works in `.sqlnb` notebooks (a small JSON
// format of ours) and in `.ipynb` notebooks beside any other kernel.

import * as vscode from "vscode";
import type { ComputeAttach } from "./computeAttach";
import type { Core } from "./core";
import { executeSql } from "./exec";
import { resultTableHtml } from "./html";
import { failureText, runsLabel, sizeLabel, span, stateLabel, computeState, type Compute } from "./model";
import { statements } from "./sqlContext";
import { parseSqlNotebook, serializeSqlNotebook, stripMagic } from "./sqlnb";
import { toTsv } from "./csv";

const SQLNB = "loamz-sqlnb";
const TYPES = [SQLNB, "jupyter-notebook"];

const loamzMeta = (n: vscode.NotebookDocument): { compute?: string } => ((n.metadata as { loamz?: { compute?: string } } | undefined)?.loamz ?? {});

export class SqlNotebooks implements vscode.Disposable {
  private readonly controllers = new Map<string, vscode.NotebookController>();
  private readonly subs: vscode.Disposable[] = [];
  private timer: ReturnType<typeof setInterval> | undefined;
  private computes: Compute[] = [];

  constructor(
    private readonly core: Core,
    private readonly attach: ComputeAttach,
  ) {
    this.subs.push(
      vscode.workspace.registerNotebookSerializer(SQLNB, new Serializer(), { transientOutputs: true }),
      vscode.commands.registerCommand("loamz.newSqlNotebook", () => this.create()),
      vscode.workspace.onDidOpenNotebookDocument((n) => this.prefer(n)),
      this.attach.onDidChange(() => void this.sync()),
      this.core.onDidChangeAuth((ok) => ok && void this.sync()),
    );
    this.timer = setInterval(() => void this.sync(), 60_000);
    void this.sync();
  }

  dispose(): void {
    if (this.timer) clearInterval(this.timer);
    this.controllers.forEach((c) => c.dispose());
    this.subs.forEach((s) => s.dispose());
  }

  /** One controller for each compute and each kind of notebook; ones for removed compute are dropped. */
  async sync(): Promise<void> {
    if (this.core.problem) return;
    try {
      this.computes = await this.core.call((c) => c.computeTargets());
    } catch {
      return; // the status bar tells the person; a kernel picker that fails quietly is better than a message every minute
    }
    const now = Date.now();
    const live = new Set<string>();
    for (const compute of this.computes) {
      for (const type of TYPES) {
        const id = `loamz.${type}.${compute.id}`;
        live.add(id);
        let ctl = this.controllers.get(id);
        if (!ctl) {
          ctl = vscode.notebooks.createNotebookController(id, type, `Loamz: ${compute.name}`);
          ctl.supportedLanguages = ["sql"];
          ctl.supportsExecutionOrder = true;
          const made = ctl;
          ctl.executeHandler = (cells, notebook) => this.runCells(cells, notebook, made, compute.id);
          ctl.onDidChangeSelectedNotebooks(({ notebook, selected }) => selected && void this.selected(notebook, compute.id));
          this.controllers.set(id, ctl);
        }
        ctl.label = `Loamz: ${compute.name}`;
        const state = computeState(compute, now);
        ctl.description = `${stateLabel[state]} · ${sizeLabel(compute)}`;
        ctl.detail = `${runsLabel(compute)} · runs SQL cells`;
      }
    }
    for (const [id, ctl] of this.controllers) {
      if (!live.has(id)) {
        ctl.dispose();
        this.controllers.delete(id);
      }
    }
    vscode.workspace.notebookDocuments.forEach((n) => this.prefer(n));
  }

  /** Offers the notebook's own compute, or the attached one, first in its kernel picker. */
  private prefer(n: vscode.NotebookDocument): void {
    const want = loamzMeta(n).compute ?? this.attach.current?.id;
    if (!want) return;
    this.controllers.get(`loamz.${n.notebookType}.${want}`)?.updateNotebookAffinity(n, vscode.NotebookControllerAffinity.Preferred);
  }

  private async selected(n: vscode.NotebookDocument, computeId: string): Promise<void> {
    const compute = this.computes.find((c) => c.id === computeId);
    if (compute) await this.attach.attach(compute);
    if (n.notebookType === SQLNB && loamzMeta(n).compute !== computeId) {
      const edit = new vscode.WorkspaceEdit();
      edit.set(n.uri, [vscode.NotebookEdit.updateNotebookMetadata({ ...n.metadata, loamz: { ...loamzMeta(n), compute: computeId } })]);
      await vscode.workspace.applyEdit(edit);
    }
  }

  private async create(): Promise<void> {
    const data = new vscode.NotebookData([
      new vscode.NotebookCellData(vscode.NotebookCellKind.Markup, "# SQL notebook\nPick a Loamz compute in the kernel picker (top right), then run a cell.", "markdown"),
      new vscode.NotebookCellData(vscode.NotebookCellKind.Code, "SELECT * FROM nyc.main.trips LIMIT 10", "sql"),
    ]);
    const doc = await vscode.workspace.openNotebookDocument(SQLNB, data);
    await vscode.window.showNotebookDocument(doc);
  }

  private async runCells(cells: vscode.NotebookCell[], _n: vscode.NotebookDocument, ctl: vscode.NotebookController, computeId: string): Promise<void> {
    for (const cell of cells) await this.runCell(cell, ctl, computeId);
  }

  private async runCell(cell: vscode.NotebookCell, ctl: vscode.NotebookController, computeId: string): Promise<void> {
    const exec = ctl.createNotebookCellExecution(cell);
    exec.start(Date.now());
    await exec.clearOutput();
    const cancel = new vscode.CancellationTokenSource();
    exec.token.onCancellationRequested(() => cancel.cancel());
    const text = (items: vscode.NotebookCellOutputItem[]) => exec.replaceOutput([new vscode.NotebookCellOutput(items)]);
    let ok = true;
    try {
      const compute = this.computes.find((c) => c.id === computeId);
      const all = statements(stripMagic(cell.document.getText()));
      if (!compute) {
        await text([vscode.NotebookCellOutputItem.error(new Error("This compute was removed. Pick another in the kernel picker."))]);
        ok = false;
      } else if (!all.length) {
        await text([vscode.NotebookCellOutputItem.text("There is no SQL in this cell.", "text/plain")]);
      }
      for (const s of compute ? all : []) {
        const done = await executeSql(this.core, this.attach, s.text, cancel.token, compute);
        if (!done) {
          ok = false;
          await text([vscode.NotebookCellOutputItem.error(new Error(cancel.token.isCancellationRequested ? "Cancelled." : "The statement did not run. See the message in the corner."))]);
          break;
        }
        const why = failureText(done.run);
        if (why) {
          ok = false;
          await text([vscode.NotebookCellOutputItem.error(new Error(why))]);
          break;
        }
        const seconds = done.run.run_ms !== undefined && done.run.run_ms >= 0 ? span(done.run.run_ms) : undefined;
        if (done.run.result) {
          await text([
            vscode.NotebookCellOutputItem.text(resultTableHtml(done.run.result, { seconds }), "text/html"),
            vscode.NotebookCellOutputItem.text(toTsv(done.run.result.columns, done.run.result.rows), "text/plain"),
          ]);
        } else {
          await text([vscode.NotebookCellOutputItem.text(`Done${seconds ? ` in ${seconds}` : ""}.`, "text/plain")]);
        }
      }
    } catch (e) {
      ok = false;
      await text([vscode.NotebookCellOutputItem.error(e instanceof Error ? e : new Error(String(e)))]);
    } finally {
      cancel.dispose();
      exec.end(ok, Date.now());
    }
  }
}

class Serializer implements vscode.NotebookSerializer {
  deserializeNotebook(content: Uint8Array): vscode.NotebookData {
    const nb = parseSqlNotebook(new TextDecoder().decode(content));
    const data = new vscode.NotebookData(
      nb.cells.map((c) => new vscode.NotebookCellData(c.kind === "markdown" ? vscode.NotebookCellKind.Markup : vscode.NotebookCellKind.Code, c.source, c.kind === "markdown" ? "markdown" : "sql")),
    );
    if (nb.compute) data.metadata = { loamz: { compute: nb.compute } };
    return data;
  }

  serializeNotebook(data: vscode.NotebookData): Uint8Array {
    const compute = (data.metadata as { loamz?: { compute?: string } } | undefined)?.loamz?.compute;
    return new TextEncoder().encode(
      serializeSqlNotebook({
        compute,
        cells: data.cells.map((c) => ({ kind: c.kind === vscode.NotebookCellKind.Markup ? ("markdown" as const) : ("code" as const), source: c.value })),
      }),
    );
  }
}

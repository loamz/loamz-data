// Run file: a Python file on the attached machine, as a job. A file inside a code volume runs in place (it can import its neighbours); any
// other file is sent as the script. Then the run is followed and its output shown.

import * as path from "node:path";
import * as vscode from "vscode";
import type { JobRequest } from "./client";
import type { ComputeAttach } from "./computeAttach";
import { runUrl } from "./config";
import type { Core } from "./core";
import { cannotRunFiles, follow, readyToRun } from "./exec";
import { failureText, formatRunOutput, stateWords, type Run } from "./model";
import { volumeForFile } from "./settings";

/** The volume a file's output goes to: the one kept in the settings, or the person picks one now. */
export async function ensureOutputVolume(core: Core): Promise<string | undefined> {
  if (core.settings.outputVolume) return core.settings.outputVolume;
  return selectOutputVolume(core);
}

export async function selectOutputVolume(core: Core): Promise<string | undefined> {
  let hits;
  try {
    hits = await core.call((c) => c.search("", "volume"));
  } catch (e) {
    core.report(e, "listing volumes");
    return undefined;
  }
  if (!hits.length) {
    void vscode.window.showInformationMessage("Loamz: there is no volume to leave output in. Make one in the Catalog of the console.");
    return undefined;
  }
  const pick = await vscode.window.showQuickPick(
    hits.map((h) => ({ label: h.path, description: h.id === core.settings.outputVolume ? "current" : undefined, id: h.id })),
    { title: "Where should a run leave its output?", placeHolder: "Pick a volume you can write to" },
  );
  if (!pick) return undefined;
  await core.updateSettings({ outputVolume: pick.id });
  return pick.id;
}

export const RUN_SCHEME = "loamz-run";

export function registerRunFile(core: Core, attach: ComputeAttach, reveal: (run: Run) => Promise<void>): vscode.Disposable {
  return vscode.commands.registerCommand("loamz.runFile", async (target?: vscode.Uri) => {
    const doc = target ? await vscode.workspace.openTextDocument(target) : vscode.window.activeTextEditor?.document;
    if (!doc || doc.languageId !== "python") {
      void vscode.window.showInformationMessage("Loamz: open a Python file to run it on compute.");
      return;
    }
    if (doc.isDirty && !(await doc.save())) return;
    const compute = await attach.ensure();
    if (!compute) return;
    const no = cannotRunFiles(compute);
    if (no) {
      void vscode.window.showErrorMessage(`Loamz: ${no}`);
      return;
    }
    if (!(await readyToRun(attach, compute))) return;
    const output = await ensureOutputVolume(core);
    if (!output) return;

    const name = path.basename(doc.uri.fsPath);
    const inVolume = volumeForFile(core.settings, core.relativePath(doc.uri));
    const req: JobRequest = inVolume
      ? { title: name, file: { volume: inVolume.volume, path: inVolume.path }, inputs: [inVolume.volume], reads: [inVolume.volume], output, target: compute.id }
      : { title: name, script: doc.getText(), output, target: compute.id };

    // the progress ends when the run does; the message after it is separate, so it does not keep the progress open
    const finished = await vscode.window.withProgress({ location: vscode.ProgressLocation.Notification, title: `Loamz: running ${name} on ${compute.name}…`, cancellable: true }, async (_p, token) => {
      try {
        const started = await core.call((c) => c.submitJob(req));
        core.channel.appendLine(`${name}: started run ${started.id} on ${compute.name}${inVolume ? " (in place from a code volume)" : " (sent as a script)"}`);
        return await follow(core, started, token);
      } catch (e) {
        core.report(e, "running a file");
        return undefined;
      }
    });
    if (!finished) return;
    core.channel.appendLine(`${name}: ${stateWords[finished.state]}`);
    core.channel.appendLine(formatRunOutput(finished));
    const why = failureText(finished);
    const buttons = ["Show Output", "Open in Console"];
    const text = `${name}: ${stateWords[finished.state].toLowerCase()}${why ? `. ${why.split("\n")[0]}` : ""}`;
    const choice = await (why ? vscode.window.showErrorMessage(text, ...buttons) : vscode.window.showInformationMessage(text, ...buttons));
    if (choice === "Show Output") await reveal(finished);
    else if (choice === "Open in Console" && core.config) await vscode.env.openExternal(vscode.Uri.parse(runUrl(core.config, finished.id)));
  });
}

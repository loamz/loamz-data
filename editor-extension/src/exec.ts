// Running something on compute and following it to the end: one statement, or one job. A cancel asks the server to stop the run.

import * as vscode from "vscode";
import { ApiError } from "./client";
import type { ComputeAttach } from "./computeAttach";
import type { Core } from "./core";
import { computeState, isRunning, runsLabel, type Compute, type Run } from "./model";

const sleep = (ms: number) => new Promise<void>((r) => setTimeout(r, ms));

/** Polls a run until it ends. If the person cancels, the server is asked to stop it and the run as it stands is returned. */
export async function follow(core: Core, first: Run, token: vscode.CancellationToken, onUpdate?: (r: Run) => void): Promise<Run> {
  let run = first;
  while (isRunning(run)) {
    if (token.isCancellationRequested) {
      try {
        return await core.call((c) => c.cancelRun(run.id));
      } catch {
        return run;
      }
    }
    await sleep(800);
    run = await core.call((c) => c.run(run.id));
    onUpdate?.(run);
  }
  return run;
}

/** Makes sure a stopped serverless warehouse is started, with the person's say-so. False: do not go on. */
export async function readyToRun(attach: ComputeAttach, compute: Compute): Promise<boolean> {
  const state = computeState(compute, Date.now());
  if (state === "running") return true;
  if (state === "offline") {
    void vscode.window.showErrorMessage(`Loamz: ${compute.name} is offline: its agent is not answering.`);
    return false;
  }
  if (state === "stopped") {
    const go = await vscode.window.showInformationMessage(`${compute.name} is stopped. Start it to run this?`, { modal: false }, "Start");
    if (!go) return false;
    return attach.start(compute);
  }
  return true;
}

/** One SQL statement on the attached compute (or `onto`). Resolves to nothing when the person backed out; errors are reported here. */
export async function executeSql(core: Core, attach: ComputeAttach, sql: string, token: vscode.CancellationToken, onto?: Compute): Promise<{ run: Run; compute: Compute } | undefined> {
  const compute = onto ?? (await attach.ensure());
  if (!compute) return undefined;
  if (!(await readyToRun(attach, compute))) return undefined;
  const limit = core.config?.rowLimit ?? 1000;
  try {
    let run: Run;
    try {
      run = await core.call((c) => c.runStatement(sql, { limit, target: compute.id }));
    } catch (e) {
      if (e instanceof ApiError && e.status === 409 && /stopped/i.test(e.message)) {
        if (!(await attach.start(compute))) return undefined;
        run = await core.call((c) => c.runStatement(sql, { limit, target: compute.id }));
      } else throw e;
    }
    return { run: await follow(core, run, token), compute };
  } catch (e) {
    core.report(e, "running SQL");
    return undefined;
  }
}

/** Why a compute cannot run Python files, or nothing when it can. */
export function cannotRunFiles(c: Compute): string | undefined {
  return c.kind === "serverless" ? `${c.name} runs ${runsLabel(c).toLowerCase()}. Attach a machine to run Python files.` : undefined;
}

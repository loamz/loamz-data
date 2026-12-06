// Running something on compute and following it to the end: one statement, or one job. A cancel asks the server to stop the run.

import * as vscode from "vscode";
import type { ComputeAttach } from "./computeAttach";
import type { Core } from "./core";
import { computeState, isRunning, type Compute, type Run } from "./model";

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

/** Whether the compute can take work now; says why not when it cannot. */
export function readyToRun(compute: Compute): boolean {
  if (computeState(compute) === "running") return true;
  void vscode.window.showErrorMessage(`Loamz: ${compute.name} is offline: its agent is not answering.`);
  return false;
}

/** One SQL statement on the attached compute (or `onto`). Resolves to nothing when the person backed out; errors are reported here. */
export async function executeSql(core: Core, attach: ComputeAttach, sql: string, token: vscode.CancellationToken, onto?: Compute): Promise<{ run: Run; compute: Compute } | undefined> {
  const compute = onto ?? (await attach.ensure());
  if (!compute) return undefined;
  if (!readyToRun(compute)) return undefined;
  const limit = core.config?.rowLimit ?? 1000;
  try {
    const run = await core.call((c) => c.runStatement(sql, { limit, target: compute.id }));
    return { run: await follow(core, run, token), compute };
  } catch (e) {
    core.report(e, "running SQL");
    return undefined;
  }
}

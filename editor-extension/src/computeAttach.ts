// Attach compute: which machine or serverless warehouse the person's SQL and files run on. A status bar item shows it and opens the picker;
// the choice is kept in `.loamz/settings.json` and given to terminals as LOAMZ_COMPUTE.

import * as vscode from "vscode";
import { ApiError } from "./client";
import type { Core } from "./core";
import { canRunNow, computeState, runsLabel, sizeLabel, stateLabel, type Compute, type ComputeState } from "./model";

const ICONS: Record<ComputeState, string> = { running: "vm-running", starting: "sync~spin", stopped: "debug-stop", offline: "circle-slash" };

interface Pick extends vscode.QuickPickItem {
  compute: Compute;
}

export class ComputeAttach implements vscode.Disposable {
  readonly item = vscode.window.createStatusBarItem(vscode.StatusBarAlignment.Left, 90);
  private readonly emitter = new vscode.EventEmitter<void>();
  readonly onDidChange = this.emitter.event;
  private cache: { at: number; list: Compute[] } | undefined;
  private timer: ReturnType<typeof setInterval> | undefined;
  private readonly subs: vscode.Disposable[] = [];

  constructor(
    private readonly core: Core,
    private readonly context: vscode.ExtensionContext,
  ) {
    this.item.command = "loamz.selectCompute";
    this.subs.push(this.item, core.onDidChangeSettings(() => this.changed()), core.onDidChangeAuth(() => void this.refreshStatus()));
    this.item.show();
    this.changed();
    this.timer = setInterval(() => void this.refreshStatus(), 30_000);
  }

  dispose(): void {
    if (this.timer) clearInterval(this.timer);
    this.subs.forEach((s) => s.dispose());
    this.emitter.dispose();
  }

  /** The attached compute as the settings file names it. */
  get current(): { id: string; name: string } | undefined {
    const s = this.core.settings;
    return s.compute ? { id: s.compute, name: s.computeName ?? s.compute } : undefined;
  }

  private changed(): void {
    const c = this.current;
    const env = this.context.environmentVariableCollection;
    if (c) {
      env.replace("LOAMZ_COMPUTE", c.id);
      env.replace("LOAMZ_COMPUTE_NAME", c.name);
    } else {
      env.delete("LOAMZ_COMPUTE");
      env.delete("LOAMZ_COMPUTE_NAME");
    }
    void this.refreshStatus();
    this.emitter.fire();
  }

  /** The workspace's compute, kept for a few seconds so a status check and a picker do not both ask. */
  async list(force = false): Promise<Compute[]> {
    if (!force && this.cache && Date.now() - this.cache.at < 5_000) return this.cache.list;
    const list = await this.core.call((c) => c.computeTargets());
    this.cache = { at: Date.now(), list };
    return list;
  }

  async refreshStatus(): Promise<void> {
    if (this.core.problem) {
      this.item.text = "$(zap) Loamz: not connected";
      this.item.tooltip = this.core.problem;
      return;
    }
    if (!this.core.isSignedIn) {
      this.item.text = "$(warning) Loamz: sign in";
      this.item.tooltip = "The editor's token is missing or has expired. Open the Workspace again from the console.";
      return;
    }
    const cur = this.current;
    if (!cur) {
      this.item.text = "$(zap) Compute: none";
      this.item.tooltip = "Attach compute to run SQL and files on it";
      return;
    }
    this.item.text = `$(zap) Compute: ${cur.name}`;
    this.item.tooltip = `Compute: ${cur.name}. Click to change.`;
    try {
      const found = (await this.list(true)).find((c) => c.id === cur.id);
      if (!found) {
        this.item.text = `$(zap) Compute: ${cur.name} (gone)`;
        this.item.tooltip = "This compute was removed. Click to pick another.";
        return;
      }
      const state = computeState(found, Date.now());
      this.item.text = `$(zap) Compute: ${found.name}${state === "running" ? "" : ` (${stateLabel[state].toLowerCase()})`}`;
      this.item.tooltip = `${found.name}: ${stateLabel[state]} · ${sizeLabel(found)} · ${runsLabel(found)}. Click to change.`;
    } catch {
      /* the status stays as it was: the call itself has told the person if it matters */
    }
  }

  /** Shows the list and attaches the one picked. A stopped serverless warehouse is offered a start. */
  async select(): Promise<Compute | undefined> {
    let list: Compute[];
    try {
      list = await this.list(true);
    } catch (e) {
      this.core.report(e, "listing compute");
      return undefined;
    }
    if (!list.length) {
      void vscode.window.showInformationMessage("Loamz: this workspace has no compute yet. An admin adds it under Compute in the console.");
      return undefined;
    }
    const now = Date.now();
    const cur = this.current?.id;
    const items: Pick[] = list.map((c) => {
      const state = computeState(c, now);
      return {
        label: `$(${ICONS[state]}) ${c.name}`,
        description: `${stateLabel[state]} · ${sizeLabel(c)}${c.id === cur ? " · attached" : ""}`,
        detail: runsLabel(c),
        compute: c,
      };
    });
    const picked = await vscode.window.showQuickPick(items, { title: "Attach compute", placeHolder: "Where should SQL and files run?", matchOnDescription: true });
    if (!picked) return undefined;
    await this.attach(picked.compute);
    const state = computeState(picked.compute, Date.now());
    if (state === "stopped") {
      const go = await vscode.window.showInformationMessage(`${picked.compute.name} is stopped. Start it now?`, "Start");
      if (go) await this.start(picked.compute);
    }
    return picked.compute;
  }

  async attach(c: Compute): Promise<void> {
    await this.core.updateSettings({ compute: c.id, computeName: c.name });
  }

  /** A compute to run on: the attached one if it is still there, the only one if there is just one, else the person is asked. */
  async ensure(): Promise<Compute | undefined> {
    let list: Compute[];
    try {
      list = await this.list();
    } catch (e) {
      this.core.report(e, "listing compute");
      return undefined;
    }
    const cur = this.current;
    const found = cur && list.find((c) => c.id === cur.id);
    if (found) return found;
    if (list.length === 1 && list[0]) {
      await this.attach(list[0]);
      void vscode.window.showInformationMessage(`Loamz: attached ${list[0].name}, the only compute here.`);
      return list[0];
    }
    return this.select();
  }

  /** Starts a serverless warehouse and waits until it is not starting any more. */
  async start(target?: Compute): Promise<boolean> {
    let c = target;
    if (!c) {
      const list = await this.list(true).catch((e: unknown) => {
        this.core.report(e, "listing compute");
        return [] as Compute[];
      });
      const stopped = list.filter((x) => x.kind === "serverless" && computeState(x, Date.now()) === "stopped");
      if (!stopped.length) {
        void vscode.window.showInformationMessage("Loamz: no serverless compute is stopped.");
        return false;
      }
      const pick = await vscode.window.showQuickPick(
        stopped.map((x) => ({ label: x.name, description: sizeLabel(x), compute: x })),
        { title: "Start compute" },
      );
      c = pick?.compute;
    }
    if (!c) return false;
    const chosen = c;
    return vscode.window.withProgress({ location: vscode.ProgressLocation.Notification, title: `Starting ${chosen.name}…` }, async () => {
      try {
        await this.core.call((cl) => cl.startCompute(chosen.id));
      } catch (e) {
        if (!(e instanceof ApiError && e.status === 409)) {
          this.core.report(e, "starting compute");
          return false;
        }
      }
      for (let i = 0; i < 40; i++) {
        await new Promise((r) => setTimeout(r, 1500));
        const now = (await this.list(true).catch(() => [] as Compute[])).find((x) => x.id === chosen.id);
        if (now && computeState(now, Date.now()) !== "starting" && i >= 1) {
          void this.refreshStatus();
          return canRunNow(computeState(now, Date.now())) || now.kind === "serverless";
        }
      }
      return false;
    });
  }
}

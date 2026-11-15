// Status bar item and management for Jupyter notebook kernels on customer compute.
// Shows the active kernel state and idle time; automatically stops after 30 minutes idle.

import * as vscode from "vscode";
import type { Core } from "./core";
import { kernelStatusText, type Kernel } from "./model";

export class KernelStatus implements vscode.Disposable {
  readonly item = vscode.window.createStatusBarItem(vscode.StatusBarAlignment.Left, 85);
  private timer: ReturnType<typeof setInterval> | undefined;
  private readonly subs: vscode.Disposable[] = [];
  private activeKernel: Kernel | undefined;

  constructor(private readonly core: Core) {
    this.item.command = "loamz.kernelAction";
    this.subs.push(
      this.item,
      core.onDidChangeAuth(() => void this.refreshStatus()),
      core.onDidChangeSettings(() => void this.refreshStatus()),
      vscode.commands.registerCommand("loamz.kernelAction", () => this.manage())
    );
    this.item.show();
    void this.refreshStatus();
    // Update every 10 seconds to keep idle time fresh and detect stopped kernels
    this.timer = setInterval(() => void this.refreshStatus(), 10_000);
  }

  dispose(): void {
    if (this.timer) clearInterval(this.timer);
    this.subs.forEach((s) => s.dispose());
  }

  get currentKernel(): Kernel | undefined {
    return this.activeKernel;
  }

  async refreshStatus(): Promise<void> {
    if (this.core.problem) {
      this.item.text = "$(zap) Kernel: not connected";
      this.item.tooltip = this.core.problem;
      this.activeKernel = undefined;
      return;
    }

    if (!this.core.isSignedIn) {
      this.item.text = "$(warning) Kernel: sign in";
      this.item.tooltip = "The editor is not signed in. Open the workspace from the console.";
      this.activeKernel = undefined;
      return;
    }

    try {
      const list = await this.core.call((c) => c.kernels());
      // Pick the most relevant kernel (running/starting/idle)
      const primary = list.find((k) => k.state === "running" || k.state === "starting" || k.state === "idle") ?? list[0];
      this.activeKernel = primary;

      if (!primary) {
        this.item.text = "$(circle-slash) Kernel: none";
        this.item.tooltip = "No active notebook kernels. Click to start a kernel.";
        return;
      }

      const status = kernelStatusText(primary, Date.now());
      this.item.text = status.text;
      this.item.tooltip = status.tooltip;
    } catch {
      // Keep previous state if temporary error
      if (!this.activeKernel) {
        this.item.text = "$(circle-slash) Kernel: none";
        this.item.tooltip = "No active notebook kernels. Click to start one.";
      }
    }
  }

  async manage(): Promise<void> {
    const k = this.activeKernel;
    const items: (vscode.QuickPickItem & { action: () => Promise<void> })[] = [];

    if (k) {
      items.push({
        label: `$(debug-stop) Stop kernel: ${k.name || k.id}`,
        description: `State: ${k.state}`,
        action: async () => {
          try {
            await this.core.call((c) => c.deleteKernel(k.id));
            vscode.window.showInformationMessage(`Kernel ${k.name || k.id} stopped.`);
            await this.refreshStatus();
          } catch (e) {
            vscode.window.showErrorMessage(`Could not stop kernel: ${(e as Error).message}`);
          }
        },
      });
    }

    items.push({
      label: "$(play) Start new kernel",
      description: "Start a Python 3 Jupyter kernel on workspace compute",
      action: async () => {
        try {
          const newKernel = await this.core.call((c) => c.startKernel());
          vscode.window.showInformationMessage(`Kernel ${newKernel.name || newKernel.id} started.`);
          await this.refreshStatus();
        } catch (e) {
          vscode.window.showErrorMessage(`Could not start kernel: ${(e as Error).message}`);
        }
      },
    });

    items.push({
      label: "$(refresh) Refresh kernel status",
      action: async () => {
        await this.refreshStatus();
      },
    });

    const picked = await vscode.window.showQuickPick(items, {
      placeHolder: k ? `Active kernel: ${k.name || k.id} (${k.state})` : "No active kernel",
    });

    if (picked) {
      await picked.action();
    }
  }
}

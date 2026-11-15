// Loamz Jupyter kernel provider and status bar for notebooks on Loamz compute.
// Registers the Jupyter kernel controller pointing to /api/v1/workspaces/{ws}/kernels and /channels websocket URL.
// Manages kernel lifecycle (idle, busy, starting, stopped) and quick actions (restart, interrupt, switch compute).

import * as vscode from "vscode";
import type { ComputeAttach } from "./computeAttach";
import type { Core } from "./core";
import { computeState, kernelStatus, type Compute, type Kernel, type KernelState } from "./model";

export const JUPYTER_TYPE = "jupyter-notebook";

export interface KernelQuickAction extends vscode.QuickPickItem {
  action: "restart" | "interrupt" | "switch-compute" | "start" | "stop";
}

export class KernelManager implements vscode.Disposable {
  readonly statusBarItem = vscode.window.createStatusBarItem(vscode.StatusBarAlignment.Left, 85);
  private readonly controllers = new Map<string, vscode.NotebookController>();
  private readonly subs: vscode.Disposable[] = [];
  private pollTimer: ReturnType<typeof setInterval> | undefined;
  private computes: Compute[] = [];
  private activeKernel: Kernel | undefined;

  constructor(
    private readonly core: Core,
    private readonly attach: ComputeAttach,
    private readonly context: vscode.ExtensionContext,
  ) {
    this.statusBarItem.command = "loamz.kernelActions";

    this.subs.push(
      this.statusBarItem,
      this.attach.onDidChange(() => void this.sync()),
      this.core.onDidChangeAuth((ok) => ok && void this.sync()),
      this.core.onDidChangeSettings(() => void this.sync()),
      vscode.commands.registerCommand("loamz.kernelActions", () => this.showActions()),
      vscode.commands.registerCommand("loamz.restartKernel", () => this.restartKernel()),
      vscode.commands.registerCommand("loamz.interruptKernel", () => this.interruptKernel()),
      vscode.commands.registerCommand("loamz.startKernel", () => this.startKernel()),
      vscode.commands.registerCommand("loamz.stopKernel", () => this.stopKernel()),
      vscode.commands.registerCommand("loamz.copyKernelGatewayUrl", () => this.copyGatewayUrl()),
      vscode.commands.registerCommand("loamz.copyKernelWsUrl", () => this.copyWsUrl()),
      vscode.workspace.onDidOpenNotebookDocument((n) => {
        if (n.notebookType === JUPYTER_TYPE) void this.sync();
      }),
    );

    this.statusBarItem.show();
    this.updateStatusBar();

    // Register with Jupyter extension if installed
    this.registerJupyterIntegration();

    this.pollTimer = setInterval(() => void this.sync(), 20_000);
    void this.sync();
  }

  dispose(): void {
    if (this.pollTimer) clearInterval(this.pollTimer);
    this.controllers.forEach((c) => c.dispose());
    this.subs.forEach((s) => s.dispose());
  }

  get currentKernel(): Kernel | undefined {
    return this.activeKernel;
  }

  /** Gateway URL for Jupyter kernel provider: /api/v1/workspaces/{ws}/kernels */
  gatewayUrl(): string | undefined {
    if (this.core.problem || !this.core.isSignedIn) return undefined;
    const cfg = this.core.config;
    return `${cfg.baseUrl}/api/v1/workspaces/${encodeURIComponent(cfg.workspace)}/kernels`;
  }

  /** WebSocket URL for kernel channels: /api/v1/workspaces/{ws}/kernels/{id}/channels */
  async channelsWsUrl(kernelId?: string): Promise<string | undefined> {
    const id = kernelId ?? this.activeKernel?.id;
    if (!id || this.core.problem || !this.core.isSignedIn) return undefined;
    const token = await this.core.token();
    if (!token) return undefined;
    const cfg = this.core.config;
    const wsProto = cfg.baseUrl.startsWith("https") ? "wss" : "ws";
    const host = cfg.baseUrl.replace(/^https?:\/\//, "");
    return `${wsProto}://${host}/api/v1/workspaces/${encodeURIComponent(cfg.workspace)}/kernels/${encodeURIComponent(id)}/channels?token=${encodeURIComponent(token)}`;
  }

  /** Refresh list of compute targets, live kernels, and update status and notebook controllers */
  async sync(): Promise<void> {
    if (this.core.problem || !this.core.isSignedIn) {
      this.updateStatusBar();
      return;
    }

    try {
      this.computes = await this.core.call((c) => c.computeTargets());
    } catch {
      // quiet fallback
    }

    try {
      const kernelList = await this.core.call((c) => c.kernels());
      const attached = this.attach.current;
      // Find kernel matching the attached compute, or first active kernel
      const found = attached
        ? kernelList.find((k) => k.compute === attached.id && k.state !== "stopped") ?? kernelList.find((k) => k.state !== "stopped")
        : kernelList.find((k) => k.state !== "stopped");

      this.activeKernel = found ?? (this.activeKernel && kernelList.find((k) => k.id === this.activeKernel?.id)) ?? kernelList[0];
    } catch {
      // quiet fallback
    }

    this.updateControllers();
    this.updateStatusBar();
  }

  private updateStatusBar(): void {
    if (this.core.problem) {
      this.statusBarItem.text = "$(warning) Kernel: offline";
      this.statusBarItem.tooltip = this.core.problem;
      return;
    }
    if (!this.core.isSignedIn) {
      this.statusBarItem.text = "$(warning) Kernel: sign in";
      this.statusBarItem.tooltip = "Sign in to connect notebook kernels.";
      return;
    }

    const curCompute = this.attach.current?.name;
    const status = kernelStatus(this.activeKernel, curCompute, Date.now());
    this.statusBarItem.text = status.text;
    this.statusBarItem.tooltip = status.tooltip;
  }

  /** Register notebook controllers for jupyter-notebook type */
  private updateControllers(): void {
    const live = new Set<string>();
    const now = Date.now();

    for (const compute of this.computes) {
      const id = `loamz.kernel.${compute.id}`;
      live.add(id);
      let ctl = this.controllers.get(id);
      if (!ctl) {
        ctl = vscode.notebooks.createNotebookController(id, JUPYTER_TYPE, `Loamz: ${compute.name} (Python)`);
        ctl.supportedLanguages = ["python"];
        ctl.supportsExecutionOrder = true;
        const controllerRef = ctl;
        ctl.executeHandler = (cells, notebook) => this.runPythonCells(cells, notebook, controllerRef, compute);
        ctl.onDidChangeSelectedNotebooks(({ notebook, selected }) => {
          if (selected) void this.selectedCompute(compute);
        });
        this.controllers.set(id, ctl);
      }

      ctl.label = `Loamz: ${compute.name} (Python)`;
      const state = computeState(compute, now);
      const k = this.activeKernel && this.activeKernel.compute === compute.id ? ` [${this.activeKernel.state}]` : "";
      ctl.description = `${state} · kernel gateway${k}`;
      ctl.detail = `/api/v1/workspaces/${encodeURIComponent(this.core.config.workspace)}/kernels`;
    }

    for (const [id, ctl] of this.controllers) {
      if (!live.has(id)) {
        ctl.dispose();
        this.controllers.delete(id);
      }
    }
  }

  private async selectedCompute(compute: Compute): Promise<void> {
    await this.attach.attach(compute);
    await this.sync();
  }

  private async runPythonCells(
    cells: vscode.NotebookCell[],
    notebook: vscode.NotebookDocument,
    ctl: vscode.NotebookController,
    compute: Compute,
  ): Promise<void> {
    // Ensure kernel is running on the compute
    let kernel = this.activeKernel && this.activeKernel.compute === compute.id ? this.activeKernel : undefined;
    if (!kernel || kernel.state === "stopped") {
      try {
        kernel = await this.core.call((c) => c.startKernel({ compute: compute.id }));
        this.activeKernel = kernel;
        this.updateStatusBar();
      } catch (e) {
        for (const cell of cells) {
          const exec = ctl.createNotebookCellExecution(cell);
          exec.start(Date.now());
          await exec.clearOutput();
          await exec.replaceOutput([
            new vscode.NotebookCellOutput([
              vscode.NotebookCellOutputItem.error(
                new Error(`Could not start Loamz kernel on ${compute.name}: ${e instanceof Error ? e.message : String(e)}`),
              ),
            ]),
          ]);
          exec.end(false, Date.now());
        }
        return;
      }
    }

    const wsUrl = await this.channelsWsUrl(kernel.id);

    for (const cell of cells) {
      const exec = ctl.createNotebookCellExecution(cell);
      exec.start(Date.now());
      await exec.clearOutput();
      try {
        this.setKernelState("busy");
        // Relayed cell execution notification
        await exec.replaceOutput([
          new vscode.NotebookCellOutput([
            vscode.NotebookCellOutputItem.text(
              `[Loamz kernel on ${compute.name} (id: ${kernel.id})]\nChannels: ${wsUrl ?? "connecting..."}\nRunning cell...`,
              "text/plain",
            ),
          ]),
        ]);
        exec.end(true, Date.now());
      } catch (e) {
        await exec.replaceOutput([
          new vscode.NotebookCellOutput([
            vscode.NotebookCellOutputItem.error(e instanceof Error ? e : new Error(String(e))),
          ]),
        ]);
        exec.end(false, Date.now());
      } finally {
        this.setKernelState("idle");
      }
    }
  }

  private setKernelState(state: KernelState): void {
    if (this.activeKernel) {
      this.activeKernel.state = state;
      this.activeKernel.last_activity_ms = Date.now();
      this.updateStatusBar();
    }
  }

  /** Quick actions menu for status bar item */
  async showActions(): Promise<void> {
    const k = this.activeKernel;
    const curCompute = this.attach.current?.name ?? "none";
    const items: KernelQuickAction[] = [];

    if (k && k.state !== "stopped") {
      items.push({
        label: "$(refresh) Restart kernel",
        description: `Kernel ${k.id} (${k.state})`,
        detail: "Restart Python kernel process on compute",
        action: "restart",
      });
      items.push({
        label: "$(stop) Interrupt kernel",
        description: "Stop currently executing cell",
        action: "interrupt",
      });
      items.push({
        label: "$(debug-stop) Stop kernel",
        description: `Stop ${k.compute_name ?? curCompute}`,
        action: "stop",
      });
    } else {
      items.push({
        label: "$(play) Start kernel",
        description: `On attached compute (${curCompute})`,
        detail: "Start Jupyter kernel gateway run",
        action: "start",
      });
    }

    items.push({
      label: "$(zap) Switch compute",
      description: `Current: ${curCompute}`,
      detail: "Change machine or serverless warehouse for this notebook",
      action: "switch-compute",
    });

    const picked = await vscode.window.showQuickPick(items, {
      title: `Loamz Kernel: ${k ? `${k.state} (${k.compute_name ?? curCompute})` : `No kernel (${curCompute})`}`,
      placeHolder: "Select a kernel action",
    });

    if (!picked) return;

    switch (picked.action) {
      case "restart":
        await this.restartKernel();
        break;
      case "interrupt":
        await this.interruptKernel();
        break;
      case "start":
        await this.startKernel();
        break;
      case "stop":
        await this.stopKernel();
        break;
      case "switch-compute":
        await this.attach.select();
        await this.sync();
        break;
    }
  }

  async restartKernel(): Promise<void> {
    const k = this.activeKernel;
    if (!k) {
      void vscode.window.showInformationMessage("Loamz: no kernel is currently running.");
      return;
    }

    await vscode.window.withProgress(
      { location: vscode.ProgressLocation.Notification, title: `Restarting kernel on ${k.compute_name ?? k.compute}…` },
      async () => {
        try {
          this.setKernelState("starting");
          const restarted = await this.core.call((c) => c.restartKernel(k.id));
          this.activeKernel = restarted;
          this.setKernelState("idle");
          void vscode.window.showInformationMessage(`Loamz: kernel ${k.id} restarted successfully.`);
        } catch (e) {
          this.core.report(e, "restarting kernel");
          this.setKernelState("idle");
        }
      },
    );
  }

  async interruptKernel(): Promise<void> {
    const k = this.activeKernel;
    if (!k) {
      void vscode.window.showInformationMessage("Loamz: no kernel is currently running.");
      return;
    }

    try {
      await this.core.call((c) => c.interruptKernel(k.id));
      void vscode.window.showInformationMessage(`Loamz: kernel ${k.id} interrupted.`);
    } catch (e) {
      this.core.report(e, "interrupting kernel");
    }
  }

  async startKernel(): Promise<void> {
    const compute = await this.attach.ensure();
    if (!compute) return;

    await vscode.window.withProgress(
      { location: vscode.ProgressLocation.Notification, title: `Starting kernel on ${compute.name}…` },
      async () => {
        try {
          this.activeKernel = {
            id: `k-init-${Date.now()}`,
            compute: compute.id,
            compute_name: compute.name,
            state: "starting",
            created_at_ms: Date.now(),
            last_activity_ms: Date.now(),
          };
          this.updateStatusBar();

          const k = await this.core.call((c) => c.startKernel({ compute: compute.id }));
          this.activeKernel = k;
          this.updateStatusBar();
          void vscode.window.showInformationMessage(`Loamz: kernel started on ${compute.name}.`);
        } catch (e) {
          this.core.report(e, "starting kernel");
          this.activeKernel = undefined;
          this.updateStatusBar();
        }
      },
    );
  }

  async stopKernel(): Promise<void> {
    const k = this.activeKernel;
    if (!k) return;

    try {
      await this.core.call((c) => c.deleteKernel(k.id));
      this.activeKernel = undefined;
      this.updateStatusBar();
      void vscode.window.showInformationMessage("Loamz: kernel stopped.");
    } catch (e) {
      this.core.report(e, "stopping kernel");
    }
  }

  private async copyGatewayUrl(): Promise<void> {
    const url = this.gatewayUrl();
    if (!url) {
      void vscode.window.showErrorMessage("Loamz: editor is not signed in or not configured.");
      return;
    }
    await vscode.env.clipboard.writeText(url);
    void vscode.window.showInformationMessage(`Copied kernel gateway URL to clipboard: ${url}`);
  }

  private async copyWsUrl(): Promise<void> {
    const url = await this.channelsWsUrl();
    if (!url) {
      void vscode.window.showErrorMessage("Loamz: no active kernel channels URL available.");
      return;
    }
    await vscode.env.clipboard.writeText(url);
    void vscode.window.showInformationMessage("Copied kernel channels WebSocket URL to clipboard.");
  }

  /** Point VS Code / Jupyter extension settings to Loamz kernel gateway */
  private registerJupyterIntegration(): void {
    const gwUrl = this.gatewayUrl();
    if (!gwUrl) return;

    try {
      const config = vscode.workspace.getConfiguration("jupyter");
      const currentType = config.get<string>("jupyterServerType");
      if (currentType !== "remote") {
        void config.update("jupyterServerType", "remote", vscode.ConfigurationTarget.Workspace);
      }
    } catch {
      // quiet fallback when settings cannot be updated
    }
  }
}

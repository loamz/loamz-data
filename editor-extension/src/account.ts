// The person in the editor's Accounts menu: who the editor's token belongs to, the way a signed-in GitHub account would appear. There is
// nothing to sign in to here (the console already did that), so the provider has one session or none; the token itself is never given out.

import * as vscode from "vscode";
import type { Core } from "./core";

const ID = "loamz";

export class LoamzAccount implements vscode.AuthenticationProvider, vscode.Disposable {
  private readonly changed = new vscode.EventEmitter<vscode.AuthenticationProviderAuthenticationSessionsChangeEvent>();
  readonly onDidChangeSessions = this.changed.event;
  private session: vscode.AuthenticationSession | undefined;
  private readonly subs: vscode.Disposable[] = [];
  private readonly bar = vscode.window.createStatusBarItem(vscode.StatusBarAlignment.Right, 100);
  private email = "";

  constructor(private readonly core: Core) {
    this.bar.command = "loamz.account";
    this.subs.push(
      this.bar,
      vscode.commands.registerCommand("loamz.account", async () => {
        const open = "Open the console";
        const pick = await vscode.window.showQuickPick([{ label: this.session?.account.label ?? "Not signed in", description: this.email }, { label: open }], { title: "Loamz account" });
        const url = this.core.config?.consoleUrl;
        if (pick?.label === open && url) void vscode.env.openExternal(vscode.Uri.parse(url));
      }),
      vscode.authentication.registerAuthenticationProvider(ID, "Loamz", this, { supportsMultipleAccounts: false }),
      core.onDidChangeAuth(() => void this.refresh()),
    );
    void this.refresh();
    // The token file appears a moment after the editor starts: look again until we know who the person is.
    const retry = setInterval(() => {
      if (this.session) clearInterval(retry);
      else void this.refresh();
    }, 3000);
    this.subs.push({ dispose: () => clearInterval(retry) });
  }

  dispose(): void {
    this.subs.forEach((s) => s.dispose());
  }

  async refresh(): Promise<void> {
    const before = this.session;
    try {
      const me = await this.core.call((c) => c.me());
      this.email = me?.email ?? "";
      this.session = me ? { id: me.subject, accessToken: "loamz", account: { id: me.subject, label: me.name || me.email || me.subject }, scopes: [] } : undefined;
    } catch {
      this.session = undefined;
    }
    const label = this.session?.account.label;
    this.bar.text = label ? `$(account) ${label}` : "$(account) Loamz: not signed in";
    this.bar.tooltip = label ? `${label}${this.email ? ` · ${this.email}` : ""}\nSigned in through the console` : "Open the Workspace again from the console";
    this.bar.show();
    if (before?.id !== this.session?.id) {
      this.changed.fire({ added: this.session ? [this.session] : [], removed: before ? [before] : [], changed: [] });
      // The Accounts menu lists an account once an extension has used it: this records that this one does.
      if (this.session) void vscode.authentication.getSession(ID, [], { silent: true });
    }
  }

  async getSessions(): Promise<vscode.AuthenticationSession[]> {
    return this.session ? [this.session] : [];
  }

  async createSession(): Promise<vscode.AuthenticationSession> {
    await this.refresh();
    if (!this.session) throw new Error("The editor is not signed in. Open the Workspace again from the console.");
    return this.session;
  }

  async removeSession(): Promise<void> {
    void vscode.window.showInformationMessage("You are signed in through the console. Sign out there to leave.");
  }
}

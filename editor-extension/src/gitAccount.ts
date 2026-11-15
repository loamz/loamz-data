// The person's git sign-ins in the editor: a status bar item ("who am I on GitHub") and an entry per host in the Accounts menu, the way a
// signed-in GitHub account would appear. The tokens are saved in the console and handed to git by git-credential-loamz; they are never given
// to the extension, so the sessions here carry no token.

import * as vscode from "vscode";
import type { Core } from "./core";
import { gitStatus } from "./model";

const ID = "loamz-git";

export class GitAccounts implements vscode.AuthenticationProvider, vscode.Disposable {
  private readonly changed = new vscode.EventEmitter<vscode.AuthenticationProviderAuthenticationSessionsChangeEvent>();
  readonly onDidChangeSessions = this.changed.event;
  private sessions: vscode.AuthenticationSession[] = [];
  private items: { host: string; username: string }[] = [];
  private readonly subs: vscode.Disposable[] = [];
  private readonly bar = vscode.window.createStatusBarItem(vscode.StatusBarAlignment.Right, 99);

  constructor(private readonly core: Core) {
    this.bar.command = "loamz.gitAccount";
    this.subs.push(
      this.bar,
      vscode.commands.registerCommand("loamz.gitAccount", async () => {
        const open = "Add or change in the console";
        const pick = await vscode.window.showQuickPick(
          [...this.items.map((i) => ({ label: `$(github) ${i.username}`, description: i.host })), { label: open }],
          { title: "Git accounts" },
        );
        const url = this.core.config?.consoleUrl;
        if (pick?.label === open && url) void vscode.env.openExternal(vscode.Uri.parse(`${url}/workspace`));
      }),
      vscode.authentication.registerAuthenticationProvider(ID, "Git (through Loamz)", this, { supportsMultipleAccounts: true }),
      core.onDidChangeAuth(() => void this.refresh()),
    );
    void this.refresh();
    // The token file appears a moment after the editor starts, and a token may be saved in the console later: look again now and then.
    const again = setInterval(() => void this.refresh(), 30_000);
    this.subs.push({ dispose: () => clearInterval(again) });
    this.subs.push(vscode.window.onDidChangeWindowState((w) => w.focused && void this.refresh()));
  }

  dispose(): void {
    this.subs.forEach((s) => s.dispose());
  }

  async refresh(): Promise<void> {
    let items: { host: string; username: string }[] = [];
    try {
      items = (await this.core.call((c) => c.gitSignIns())) ?? [];
    } catch {
      items = [];
    }
    this.items = items;
    const before = this.sessions;
    this.sessions = items.map((i) => ({ id: i.host, accessToken: "managed-by-loamz", account: { id: i.host, label: `${i.username} (${i.host})` }, scopes: [] }));
    const status = gitStatus(items);
    this.bar.text = status.text;
    this.bar.tooltip = status.tooltip;
    this.bar.show();
    const key = (l: vscode.AuthenticationSession[]) => l.map((s) => s.account.label).join("|");
    if (key(before) !== key(this.sessions)) {
      this.changed.fire({ added: this.sessions, removed: before, changed: [] });
      if (this.sessions.length) void vscode.authentication.getSession(ID, [], { silent: true });
    }
  }

  async getSessions(): Promise<vscode.AuthenticationSession[]> {
    return this.sessions;
  }

  async createSession(): Promise<vscode.AuthenticationSession> {
    await this.refresh();
    const url = this.core.config?.consoleUrl;
    if (url) void vscode.env.openExternal(vscode.Uri.parse(`${url}/workspace`));
    throw new Error("Save a git token in the console (Files, Git access); it appears here by itself.");
  }

  async removeSession(): Promise<void> {
    void vscode.window.showInformationMessage("Remove a git token in the console: Files, Git access.");
  }
}

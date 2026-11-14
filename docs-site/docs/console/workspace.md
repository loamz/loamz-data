# Workspace

The Workspace (`/workspace`) is where you keep and write code: folders, files, notebooks and git repositories, in a full editor in your browser.

It is **OpenVSCode Server** (VS Code for the web, MIT licence), embedded in the console. You get the Explorer, search, tabs, the integrated terminal,
extensions and the **Source Control** panel: clone a repository, switch branches, stage, commit, pull, push, resolve merge conflicts.

- Open the terminal (Ctrl+`) to use `git`, including `git worktree` for several branches side by side.
- Your files live in the editor's own storage for you, apart from volumes. To run a file on compute, use the `loamz` command line from the terminal.
- Data stays governed: the editor holds code, and reading or writing tables and volumes goes through the API with your own sign-in.

If the page says the editor is not set up, an administrator has not started the editor service yet.

## How the editor knows who you are

Opening the Workspace starts your **editor session**: `POST /api/v1/workspaces/{ws}/ide/session`. It does three things.

- It sets the cookie `loamz_ide` for `/ide/` on this workspace's own site. The cookie cannot be read by a page's script, is sent only over https and never from another site. The proxy in front of the editor asks the server about it on every request, so only you reach your editor, and only on this workspace's site.
- It makes an **editor token** (`et_…`) and hands it to your editor. The token is you, in this workspace and no other, for 12 hours. The editor's tools (`loamz`, `mlflow`, the SDK) use it, so they see exactly what you see. A new token replaces the old one each time you open the Workspace.
- It records that you opened and started the editor in the audit log.

An editor token can do what you can do with data, but it can never change who has access to what, assign people, change entitlements, manage the account or open another editor session. That stays in your browser.

The session ends when you stop the editor (`DELETE` on the same address), when an admin removes you from the workspace (the editor and its token stop at once), when you are erased, when the workspace is deleted, or after 12 hours.

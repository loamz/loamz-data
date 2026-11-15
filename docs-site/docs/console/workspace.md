# Workspace

The Workspace (`/workspace`) is where you keep and write code: folders, files, notebooks and git repositories, in a full editor in your browser.

It is **OpenVSCode Server** (VS Code for the web, MIT licence), embedded in the console. You get the Explorer, search, tabs, the integrated terminal,
extensions and the **Source Control** panel: clone a repository, switch branches, stage, commit, pull, push, resolve merge conflicts.

- Open the terminal (Ctrl+`) to use `git`, including `git worktree` for several branches side by side.
- Your files live in the editor's own storage for you, apart from volumes. To run a file on compute, use the `loamz` command line from the terminal.
- Data stays governed: the editor holds code, and reading or writing tables and volumes goes through the API with your own sign-in.

## Tabs

One tab bar runs along the top. The first tab, **Files**, is always there: your files and the shared ones as folders to walk through. **Open in Code** on a folder or file, or **+** and a folder, opens an editor window on it as a tab of its own (the same folder again brings its tab forward). **Minimize** goes back to Files and keeps the window; **Close** asks first. All windows run in your one editor, which starts when you open the first one.

`mlflow` works in the editor with nothing to set: it signs its requests with your editor token (the `loamz` request-auth provider of the SDK), so an experiment such as `nyc.main.my_experiment` is created in this workspace and shows in the console.

An editor with no browser tab open for 30 minutes (`LOAMZ_DATA_IDE_IDLE_MINUTES`, 0 turns it off) is stopped, and costs nothing until you open the Workspace again; your files are kept.

## Jupyter Notebooks & Kernels

Create and execute Jupyter notebooks directly in the Workspace:
- **New notebook**: Click **New notebook** on the Files tab or sidebar dialog to create a standard `.ipynb` notebook.
- **Kernel lifecycle**: Kernels run on customer compute with pre-configured `import loamz` (with caller token, `loamz.sql()`, and data path helpers).
- **Extension integration**: The Loamz VS Code extension status bar displays active kernel status (idle, busy, starting, stopped), compute name, and quick actions (restart, interrupt, compute switcher).
- **Idle shutdown**: Inactive kernels automatically shut down after 30 minutes of idle time.

## Git

On the Files tab, **Git access** saves a token for a git host (GitHub, GitLab or Bitbucket; an administrator can change the list with `LOAMZ_DATA_GIT_HOSTS`). Type it once: it goes to the vault, is never shown again, and only you can save or remove it. In your editor, `git clone` and `git push` over https then work with no password prompt: git asks the `git-credential-loamz` helper, which asks the server for your token with the editor's own token (every use is in the audit log). A token is only for your own editor: a service principal, an agent or a job cannot read it, and the editor cannot save or change one. Your commits carry your name and email from your account.

If the page says the editor is not set up, an administrator has not started the editor service yet.

## How the editor knows who you are

Opening the Workspace starts your **editor session**: `POST /api/v1/workspaces/{ws}/ide/session`. It does three things.

- It sets the cookie `loamz_ide` for `/ide/` on this workspace's own site. The cookie cannot be read by a page's script, is sent only over https and never from another site. The proxy in front of the editor asks the server about it on every request, so only you reach your editor, and only on this workspace's site.
- It makes an **editor token** (`et_…`) and hands it to your editor. The token is you, in this workspace and no other, for 12 hours. The editor's tools (`loamz`, `mlflow`, the SDK) use it, so they see exactly what you see. A new token replaces the old one each time you open the Workspace.
- It records that you opened and started the editor in the audit log.

An editor token can do what you can do with data, but it can never change who has access to what, assign people, change entitlements, manage the account or open another editor session. That stays in your browser.

The session ends when you stop the editor (`DELETE` on the same address), when an admin removes you from the workspace (the editor and its token stop at once), when you are erased, when the workspace is deleted, or after 12 hours.

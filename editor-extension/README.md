# Loamz for the editor

A VS Code extension for the Workspace editor (OpenVSCode Server). It is how code written in the editor reaches Loamz Data: pick compute, run SQL and Python files on it, browse the catalog, see runs. Plan: `docs/proposals/0010-workspace-and-git.md` (stages 3 and 4).

## What it does

| | How |
|---|---|
| **Attach compute** | Status bar `⚡ Compute: <name>`; click, or `Loamz: Select Compute`. Lists the workspace's compute with state, size and what it runs. The choice is kept in `.loamz/settings.json` and given to terminals as `LOAMZ_COMPUTE`. A stopped serverless warehouse is offered a start (`Loamz: Start Compute`). If a workspace has only one compute, it is attached for you. |
| **Run SQL** | ▶ in the title of a `.sql` file, `Ctrl+Enter`, or `Loamz: Run SQL on Loamz compute`. Runs the selection, or the statement the cursor is in. Rows appear in the **Loamz Results** panel: click a header to sort, Copy, Export CSV. Errors are shown in plain words. |
| **Run file** | ▶ in the title of a `.py` file, or the Explorer's right-click menu. A file inside a code volume (listed in `.loamz/settings.json`) runs in place and can import its neighbours; any other file is sent as the script. Needs a machine (serverless compute runs SQL only) and an output volume (asked once, kept). |
| **Runs view** | Recent statements and jobs, with state and age. Click for the output; inline: Open in Console, Cancel. |
| **Catalog view** | catalogs → schemas → tables (with columns), views, volumes. Inline: Insert full name, Preview rows (`SELECT * … LIMIT 100`). The search icon finds a table by words. |
| **SQL notebooks** | New file type `.sqlnb` (`Loamz: New SQL Notebook`), and SQL cells in `.ipynb`. The kernel picker lists `Loamz: <compute>`; SQL cells run there and render a table. Python cells are not handled by this extension. |
| **SQL completion** | In `.sql` files: `nyc.` offers schemas, `nyc.main.` tables, `t.` the columns of the table `t` stands for, and unqualified names offer the columns of the tables in the statement. |

## Setup

The extension reads three things, from the editor's environment or from settings (a setting wins when not empty):

| Environment | Setting | Meaning |
|---|---|---|
| `LOAMZ_URL` | `loamz.url` | Address of the Loamz Data server |
| `LOAMZ_WORKSPACE` | `loamz.workspace` | Workspace id |
| `LOAMZ_TOKEN_FILE` | `loamz.tokenFile` | File holding the editor's token. It is **read again for every request**, so the editor's manager can renew it without a restart. |
| `LOAMZ_CONSOLE_URL` | `loamz.consoleUrl` | Console address of the workspace, for Open in Console |

Without them the status bar says `Loamz: not connected`; with a missing or refused token it says `Loamz: sign in`. The token is never logged or put in a message.

In the web editor, *user* settings live in the browser; set the connection in the server's **machine** settings (`<data dir>/Machine/settings.json`) or, better, in the environment of the editor's container.

## Build and install

```bash
scripts/build-editor-extension.sh            # typecheck, test, bundle, package -> editor-extension/loamz.vsix
openvscode-server --install-extension loamz.vsix
```

Development: `cd editor-extension && pnpm install && pnpm test && pnpm run build`. Source layout: pure logic with no `vscode` import (`client`, `config`, `settings`, `sqlContext`, `catalogCache`, `csv`, `html`, `model`, `sqlnb`, tested with vitest) and thin VS Code wiring around it (`core`, `computeAttach`, `runSql`, `runFile`, `runsView`, `catalogView`, `completion`, `notebook`, `results`, `extension`).

## Not here yet

Python cells running on compute (a kernel on the machine: stage 4b), `python_path` and environments for runs (stages 3 and 5, server side), secrets for runs, schedule from the editor, and theme hand-off from the console.

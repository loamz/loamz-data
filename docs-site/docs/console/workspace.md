# Workspace

The Workspace (`/workspace`) is where you keep and write code: folders, files, notebooks and git repositories, in a full editor in your browser.

It is **OpenVSCode Server** (VS Code for the web, MIT licence), embedded in the console. You get the Explorer, search, tabs, the integrated terminal,
extensions and the **Source Control** panel: clone a repository, switch branches, stage, commit, pull, push, resolve merge conflicts.

- Open the terminal (Ctrl+`) to use `git`, including `git worktree` for several branches side by side.
- Your files live in the editor's own storage for you, apart from volumes. To run a file on compute, use the `loamz` command line from the terminal.
- Data stays governed: the editor holds code, and reading or writing tables and volumes goes through the API with your own sign-in.

If the page says the editor is not set up, an administrator has not started the editor service yet.

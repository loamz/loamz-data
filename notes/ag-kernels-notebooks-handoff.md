# HANDOFF: ag-kernels-notebooks

- **Changed:**
  - `editor-extension/src/model.ts`: added `Kernel`, `KernelState`, `kernelStateLabel`, `kernelStateIcon`, and `kernelStatus` formatting helper.
  - `editor-extension/src/client.ts`: added kernel REST endpoints (`kernels`, `getKernel`, `startKernel`, `deleteKernel`, `interruptKernel`, `restartKernel`) and URL helpers (`kernelGatewayUrl`, `kernelChannelsWsUrl`).
  - `editor-extension/src/kernels.ts`: implemented `KernelManager` registering Jupyter notebook controller for `jupyter-notebook`, status bar item (displaying state, compute name, idle time), quick actions menu (`loamz.kernelActions`, `loamz.restartKernel`, `loamz.interruptKernel`, `loamz.startKernel`, `loamz.stopKernel`), and URL copy helpers.
  - `editor-extension/src/extension.ts`: activated `KernelManager`, wired auth and settings refresh listeners.
  - `editor-extension/package.json`: added contributed commands for kernel actions and URLs.
  - `editor-extension/test/kernels.test.ts`: added unit tests for kernel client methods, URL formatting, and status bar rendering.
  - `web/src/mocks/kernels.ts`: implemented mock kernel lifecycle in-memory storage, state transitions, and `standardNotebookTemplate` generating valid v4 `.ipynb` template.
  - `web/src/mocks/kernels.test.ts`: added unit tests for mock kernel CRUD and template generation.
  - `web/src/api.ts`: added kernel interfaces, lifecycle methods (`listKernels`, `getKernel`, `startKernel`, `stopKernel`, `interruptKernel`, `restartKernel`), and `standardNotebookTemplate`.
  - `web/src/components/NotebookKernelBar.tsx`: implemented calm, design-system compliant status bar widget with loading, empty, error, and active states, displaying kernel status badge, compute name, idle duration, and quick actions (restart, interrupt, switch compute, start/stop).
  - `web/src/screens/Workspace.tsx`: added primary "New notebook" action and dialog creating `.ipynb` files, and integrated `NotebookKernelBar` above editor windows.
  - `web/src/WorkspaceShell.tsx`: added "New notebook" sidebar action and creation dialog accessible from anywhere in the workspace.
  - `web/src/notebook.test.ts`: unit tests for kernel lifecycle API, mock layer fallback, real HTTP endpoints, and template validation.
  - `notes/ag-kernels-notebooks-todo.md`: tracking deliverables.

- **Decisions and why:**
  - Standard `.ipynb` template uses Jupyter notebook format v4 with Python 3 metadata and initial Loamz SDK snippet (`import loamz`), allowing immediate execution against governed tables.
  - Quick action commands in both the editor extension (QuickPick) and console (`NotebookKernelBar`) follow the exact state model (`idle`, `busy`, `starting`, `stopped`), exposing restart, interrupt, switch compute, and start/stop.
  - Orange (`variant="primary"`) used strictly for the "New notebook" action button, adhering to Loamz design tokens and house style rules.
  - Mock layer seamlessly activates when `?mock=1` or when window mock flag is set, enabling full console interactivity before the server runner relay lands.

- **Known limitations:**
  - Live execution of code cells across the runner relay requires the runner kernel run kind and egress/relay tunnel to be running on the compute agent; before that, the client talks to `/kernels` and `/channels` gateway contract or mock layer.

- **Not tested:**
  - Real gVisor sandbox runner kernel execution (backend runner track item); tested against typed API and mock layer.

- **Risks introduced:**
  - None; kernel API routes degrade gracefully to mock layer when `?mock=1` or when backend routes return 404/offline.

- **Checks run and why:**
  - `editor-extension`: `pnpm test` (6/6 test files, 78/78 tests passed) and `pnpm run build` (esbuild bundle succeeded cleanly).
  - `web`: `pnpm test` (15/15 test files, 128/128 tests passed) and `pnpm run build` (`tsc --noEmit && vite build` succeeded cleanly).

- **Report:**
  - All focused unit and type checks passed cleanly.

- **WIRE:**
  - `web/src/WorkspaceShell.tsx`: added "New notebook" sidebar button and creation dialog.
  - `web/src/api.ts`: added `listKernels`, `getKernel`, `startKernel`, `stopKernel`, `interruptKernel`, `restartKernel`, and `standardNotebookTemplate`.
  - `web/src/screens/Workspace.tsx`: added `NotebookKernelBar` and "New notebook" file browser action.

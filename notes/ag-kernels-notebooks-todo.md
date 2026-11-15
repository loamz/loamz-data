# ag-kernels-notebooks todo

- [x] Editor extension: Add kernel types, API methods, and websocket channel URL builders to client.ts and model.ts
- [x] Editor extension: Implement `editor-extension/src/kernels.ts` with Jupyter kernel provider registration, status bar item (idle, busy, starting, stopped, compute name), and quick actions (restart, interrupt, switch compute)
- [x] Editor extension: Register kernel provider and commands in extension.ts and package.json
- [x] Editor extension: Unit tests in `editor-extension/test/kernels.test.ts`
- [x] Console: Mock layer in `web/src/mocks/kernels.ts` (when ?mock=1)
- [x] Console: Kernel lifecycle API and standard notebook template in `web/src/api.ts`
- [x] Console: Kernel lifecycle status bar / control component `web/src/components/NotebookKernelBar.tsx`
- [x] Console: "New notebook" action and dialog in Workspace shell and file browser creating `.ipynb` files
- [x] Console: Connect notebook view / editor in Workspace to the kernel lifecycle API
- [x] Console: Unit tests in `web/src/` for kernels, mock layer, and notebook creation
- [x] Verification: Run `pnpm test` in `web` and `editor-extension`
- [x] Handoff documentation in `notes/ag-kernels-notebooks-handoff.md`

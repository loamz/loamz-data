# Connections and notebook surfaces (ag-connections-notebooks)

- [x] 1. Mock layer in `web/src/mocks/connections.ts` (active when `?mock=1` or fallback on 404/501) and API contracts in `web/src/api.ts`
- [x] 2. Settings Connections tab (`web/src/screens/settings/Connections.tsx`): admin only, table (name, kind, host, last tested, used by), create dialog by kind with write-only secret, Test button with result, delete with confirmation and warning of what uses it; wired into `Settings.tsx` and `route.ts`
- [x] 3. Bring-data-in path in `web/src/components/ingest/`: choose connection, tables or query, 20-row preview from test route, target `catalog.schema.table`, mode and key, Run, shows the run; wired into IngestWizard / Jobs
- [x] 4. Workspace New notebook action: starts kernel (`POST /kernels`) and opens notebook in editor; `editor-extension/src/kernels.ts` status bar shows kernel and idle time
- [x] 5. Loading, empty, error, and 404 states; light/dark themes, responsive phone layout; focused unit tests in web and editor-extension
- [x] 6. Verification with `pnpm test` and `scripts/full-check.sh --quick`, and handoff report in `notes/ag-connections-notebooks-handoff.md`

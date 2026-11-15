# ag-alerts-pages todo

- [x] 1. Mock layer in `web/src/mocks/alerts.ts` covering `/alerts` API (store, seed alerts, evaluation, check now, pause, resume, history, switched on by `?mock=1` or 404 fallback)
- [x] 2. API client functions and types in `web/src/api.ts` (Alert, AlertCondition, AlertNotify, listAlerts, getAlert, createAlert, updateAlert, deleteAlert, checkAlert, pauseAlert, resumeAlert, getAlertHistory)
- [x] 3. Routes and navigation in `web/src/route.ts`, `web/src/WorkspaceShell.tsx`, and `web/src/components/EditorPane.tsx` (`alerts`, `alert`, `alert-new`, sidebar item, left pane in SQL editor)
- [x] 4. Shared components in `web/src/components/alerts/` (state dot, condition builder, cadence picker, notify editor/summary)
- [x] 5. Alerts list screen in `web/src/screens/alerts/AlertsList.tsx` (name, state dot ok/triggered/error, last checked, schedule, owner, notify summary, row actions)
- [x] 6. Create / Edit alert screen in `web/src/screens/alerts/AlertDetail.tsx` (query picker / SQL editor, condition builder, schedule, notify, Run now with result & verdict, History tab, pause/resume, 404 state)
- [x] 7. Unit tests in `web/src/units.test.ts` / `web/src/alerts.test.ts`
- [x] 8. Step in `web/e2e/workflow.spec.mjs` verifying alert creation, check now, and verdict
- [ ] 9. Run checks (`pnpm test`, `tsc --noEmit`) and write `notes/ag-alerts-pages-handoff.md`

# ag-pipelines-pages todo

- [x] 1. Mock layer in `web/src/mocks/pipelines.ts` covering `GET/POST /pipelines...` of the addendum (switched on by `?mock=1` or fallback)
- [x] 2. API client functions and types in `web/src/api.ts` (list, get, runs, run, cancel, retry step, pause, resume) near the end of file
- [x] 3. Routes and navigation in `web/src/route.ts` and `web/src/WorkspaceShell.tsx` (`pipelines` = list, `pipelines/<id>` = page, `pipelines-airflow/<path>` = existing Airflow frame), with sidebar highlighted and search working
- [x] 4. Pipelines list screen in `web/src/screens/pipelines/PipelinesList.tsx`
- [x] 5. Pipeline detail page header in `web/src/screens/pipelines/PipelineDetail.tsx`
- [x] 6. Runs tab with duration bar chart, run history, expandable step runs, retry step, cancel run
- [x] 7. Graph tab with left-to-right DAG layout by dependency depth, step states from latest run, step details modal/drawer/pane
- [x] 8. Definition, Permissions, and Audit tabs integration
- [x] 9. Unit tests in `web/src/units.test.ts`
- [x] 10. e2e workflow test step in `web/e2e/workflow.spec.mjs` and docs in `docs-site/docs/console/pipelines.md`
- [ ] 11. Run checks and generate `notes/ag-pipelines-pages-handoff.md`

# Handoff: One look across the console, MLflow, Superset and Airflow (`task/ag-uniform-look`)

## What Changed
1. **Computed Token Bridge (`web/src/theme.ts`, `AirflowView.tsx`, `DashboardsView.tsx`, `MlflowView.tsx`, `server/server/src/governance/workspaces/tool_door.rs`)**:
   - Added `readFrameTokens()` and `postFrameTokens()` in `web/src/theme.ts` to read `--background`, `--surface`, `--card`, `--border`, `--foreground`, `--muted`, `--accent`, `--accent-2` from `:root` and post `{ loamz: "<name>-tokens", tokens: { "--loamz-background", "--loamz-surface", "--loamz-card", "--loamz-border", "--loamz-text", "--loamz-muted", "--loamz-accent", "--loamz-accent-2" } }` to each framed tool on load, on `<name>-ready`, and on theme change.
   - Extended `tool_door::bridge` to validate incoming `<name>-tokens` messages (origin-checked against `parentOrigin`, allowlisted `--loamz-*` keys, CSS color regex + length <= 64), apply them to `document.documentElement.style`, cache in `sessionStorage` for instant paint on reload, and set `data-loamz-dark`.
2. **Superset (`deploy/superset/superset_config.py`, `server/server/src/work/superset/door.rs`)**:
   - Configured `THEME_DEFAULT` and `THEME_DARK` in `deploy/superset/superset_config.py` with the console's font (`Geist`), radii (`8`/`12`/`6`), neutral grey surfaces/borders (`colorBgBase`, `colorBgLayout`, `colorBgContainer`, `colorBorder`, `colorText`, `colorTextSecondary`, `colorTextTertiary`, `colorTextDescription`, `colorTextPlaceholder`, `colorTextDisabled`), violet selected/tabs/links (`#7c3aed` / `#a177f5`), and orange primary buttons (`Button` component override `#f95716` / `#ff8a47` with dark text).
   - Updated `HIDE` CSS in `work/superset/door.rs` using `var(--loamz-*)` tokens for top navbar (`var(--loamz-background)` + `1px solid var(--loamz-border)`), dark-mode logo visibility, primary/secondary buttons (eliminating the dull violet fill on `Bulk select`), cards, tables, tabs (`var(--loamz-text)` on 12% accent tint), and empty-state/placeholder text.
3. **MLflow (`server/server/src/ai/mlflow/door.rs`)**:
   - Removed hard-coded hex values from `TOOL.on_start` and replaced hue-rotation in `DARK_FIX` with role-based token mapping onto `var(--loamz-*)` (preserving `svg`/`circle`/`path`/`recharts`/`plotly` chart and run-colour dots).
   - Styled sidebar (`var(--loamz-surface)`), page (`var(--loamz-background)`), links/breadcrumbs (`var(--loamz-accent)`), selected nav/tabs (`var(--loamz-text)` on 12% accent tint), table headers/rows, and primary (`var(--loamz-accent-2)`) / secondary (`var(--loamz-border)`) buttons.
4. **Airflow (`server/server/src/compute/pipelines/door.rs`)**:
   - Synced Chakra UI `.dark` class and `data-theme` in `TOOL.on_start`.
   - Mapped Chakra CSS variables (`--chakra-colors-bg*`, `--chakra-colors-fg*`, `--chakra-colors-border`) and sidebar/page/link/button/selected rules to `var(--loamz-*)`.
5. **Contrast Proof (`scripts/frame-contrast.mjs` & `notes/ag-uniform-look/`)**:
   - Added `scripts/frame-contrast.mjs` (Playwright, light & dark, >= 4.5:1 normal text and >= 3:1 large text/icons) and saved before/after screenshots in `notes/ag-uniform-look/`.

## Upstream `web/src/design/` Token Note
- `web/src/design/` was **not** modified (per `tasks/ag-uniform-look.md`).
- In `web/src/design/tokens.css` (light mode), `--accent-2` (`#f95716`) paired with `--accent-2-foreground` (`#ffffff`) measures **3.28:1** on normal-sized primary button text (`New catalog` on Catalog). Upstream in `loamz-chat`, either set `--accent-2-foreground: #090a0f` in `:root` (6.0:1) or darken `--accent-2` to `#c2410c` (5.1:1 with `#ffffff`). `scripts/frame-contrast.mjs` flags this single element as `UPSTREAM-TOKEN`.

## Contrast Table (`scripts/frame-contrast.mjs`, after)

| Screen | Theme | Role | Ratio | Min | Pass | Sample |
|---|---|---|---|---|---|---|
| catalog | light | text | 5.06 | 4.5 | PASS | BI |
| catalog | light | link | 12.72 | 4.5 | PASS | Catalog |
| catalog | light | button | 3.28 | 4.5 | UPSTREAM-TOKEN | New catalog |
| catalog | light | selected | 12.72 | 4.5 | PASS | Catalog |
| mlflow-experiments | light | text | 4.61 | 3 | PASS | Create your first experiment |
| mlflow-experiments | light | link | 5.7 | 4.5 | PASS | AI Registry |
| mlflow-experiments | light | button | 5.02 | 3 | PASS | <icon> |
| mlflow-experiments | light | selected | 16.5 | 4.5 | PASS | Experiments |
| mlflow-registry | light | text | 4.69 | 4.5 | PASS | Model training |
| mlflow-registry | light | link | 5.23 | 4.5 | PASS | Learn more |
| mlflow-registry | light | button | 5.02 | 3 | PASS | <icon> |
| mlflow-registry | light | selected | N/A | 4.5 | PASS | (none) |
| superset-home | light | text | 18.14 | 4.5 | PASS | SQL |
| superset-home | light | link | 18.14 | 4.5 | PASS | Datasets |
| superset-home | light | button | N/A | 4.5 | PASS | (none) |
| superset-home | light | selected | N/A | 4.5 | PASS | (none) |
| superset-sqllab | light | text | 5.43 | 4.5 | PASS | Select schema |
| superset-sqllab | light | link | 18.14 | 4.5 | PASS | Datasets |
| superset-sqllab | light | button | 6.03 | 3 | PASS | <icon> |
| superset-sqllab | light | selected | 16.5 | 4.5 | PASS | Add a new tab |
| superset-explore | light | text | 5.93 | 4.5 | PASS | Actions |
| superset-explore | light | link | 18.14 | 4.5 | PASS | Datasets |
| superset-explore | light | button | 6.03 | 3 | PASS | Chart |
| superset-explore | light | selected | 18.14 | 4.5 | PASS | Charts |
| airflow-pipelines | light | text | 3.62 | 3 | PASS | 0 |
| airflow-pipelines | light | link | 5.23 | 4.5 | PASS | 0 Active Dags |
| airflow-pipelines | light | button | 19.78 | 4.5 | PASS | Newest First |
| airflow-pipelines | light | selected | N/A | 4.5 | PASS | (none) |
| catalog | dark | text | 5.55 | 4.5 | PASS | system |
| catalog | dark | link | 11.96 | 4.5 | PASS | Catalog |
| catalog | dark | button | 6.86 | 3 | PASS | <icon> |
| catalog | dark | selected | 11.96 | 4.5 | PASS | Catalog |
| mlflow-experiments | dark | text | 6.42 | 4.5 | PASS | Model training |
| mlflow-experiments | dark | link | 5.08 | 3 | PASS | <icon> |
| mlflow-experiments | dark | button | 6.42 | 3 | PASS | <icon> |
| mlflow-experiments | dark | selected | 12.82 | 4.5 | PASS | Experiments |
| mlflow-registry | dark | text | 6.42 | 4.5 | PASS | Model training |
| mlflow-registry | dark | link | 5.08 | 3 | PASS | <icon> |
| mlflow-registry | dark | button | 6.42 | 3 | PASS | <icon> |
| mlflow-registry | dark | selected | N/A | 4.5 | PASS | (none) |
| superset-home | dark | text | 15.12 | 4.5 | PASS | Saved queries |
| superset-home | dark | link | 16.44 | 4.5 | PASS | Dashboards |
| superset-home | dark | button | N/A | 4.5 | PASS | (none) |
| superset-home | dark | selected | N/A | 4.5 | PASS | (none) |
| superset-sqllab | dark | text | 5.13 | 4.5 | PASS | Select schema |
| superset-sqllab | dark | link | 16.44 | 4.5 | PASS | Dashboards |
| superset-sqllab | dark | button | 7.66 | 3 | PASS | <icon> |
| superset-sqllab | dark | selected | 12.75 | 4.5 | PASS | Add a new tab |
| superset-explore | dark | text | 6.49 | 4.5 | PASS | Name |
| superset-explore | dark | link | 16.44 | 4.5 | PASS | Dashboards |
| superset-explore | dark | button | 7.66 | 3 | PASS | Bulk select |
| superset-explore | dark | selected | 16.44 | 4.5 | PASS | Charts |
| airflow-pipelines | dark | text | 3.62 | 3 | PASS | 0 |
| airflow-pipelines | dark | link | 5.08 | 3 | PASS | <icon> |
| airflow-pipelines | dark | button | 15.12 | 4.5 | PASS | Newest First |
| airflow-pipelines | dark | selected | N/A | 4.5 | PASS | (none) |

## What Was Checked & What Could Not Be Checked
- **Checked**:
  - `cd web && pnpm exec tsc --noEmit && pnpm test` (`12 passed (12)`, `139 passed (139)`).
  - `cargo clippy -p loamz-data-server --all-targets -- -D warnings` and `cargo test -p loamz-data-server --lib tool_door` (`4 passed; 0 failed`).
  - `git grep` on `tool_door.rs`, `mlflow/door.rs`, `superset/door.rs`, `pipelines/door.rs` confirmed zero hardcoded hex colors.
  - `scripts/frame-contrast.mjs` exited `0` against an isolated `loamz-data` + `mlflow` + `superset` + `airflow` + Vite stack.
- **Not checked**:
  - Individual populated MLflow run comparison / Superset populated dashboard with live chart renders (tested against a fresh unseeded isolated stack: MLflow Experiments & Registry, Superset Home / SQL Lab / Charts list, Airflow Dashboard).
  - Full `scripts/full-check.sh --quick` across all unrelated server modules.

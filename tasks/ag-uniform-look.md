# One look across the console, MLflow, Superset and Airflow (branch task/ag-uniform-look)

Read `tasks/README.md`, `AGENTS.md`, `web/src/design/DESIGN.md`. Worktree `../loamz-data-ag-uniform-look`. Tests: 2-minute rule, heavy commands only
through `scripts/heavy.sh`. Do not touch the dev stack on 8020/5180/8097/5100/8095 (start your own server and Vite on free ports, as the e2e does).

## Why
The owner looked at MLflow and Superset inside the console and says the colours do not look good: they want the whole app uniform, attractive and
simple. What is wrong now (their screenshots, dark mode):
- MLflow: links and breadcrumbs are a dim violet on near-black (hard to read), the selected "Created" column and row hover are a muddy purple block,
  header rows, the left nav and the page use different greys from the console's sidebar, the focus and selected states differ from the console's.
- Superset: the top bar is a lighter grey than the page, buttons are a dull violet fill with violet text (low contrast), cards and tabs use their own
  greys, the logo is dim.
- Both use their own fonts, radii and borders. The console's own rules: violet = selected, links and focus; orange = the one primary action;
  neutral greys; one border colour; the console's font (see tokens).

## Source of truth
The console's tokens (`web/src/design/tokens.css`: `--background`, `--surface`, `--card`, `--border`, `--foreground`, `--muted`, `--accent`,
`--accent-2`, `--sidebar-bg`, radii, font, light and dark). **Never edit `web/src/design/`** (it is copied from loamz-chat): if a token needs
changing, write the exact change you want in `notes/ag-uniform-look-handoff.md` and the lead does it upstream. Do not invent new colours: use the
tokens, with at most the two accents. Fewer colours and fewer tints make it simpler: remove a tint rather than recolour it.

## Do
1. **Make the tools follow the tokens, not copy hex values.** The console already tells each frame light or dark through the bridge
   (`work/tool_door.rs` and `ai/mlflow/door.rs`, `work/superset/door.rs`, `compute/pipelines/door.rs`). Extend it: the console reads its computed token
   values and sends them (on load and on theme change) so a frame gets `--loamz-background`, `--loamz-surface`, `--loamz-card`, `--loamz-border`,
   `--loamz-text`, `--loamz-muted`, `--loamz-accent`, `--loamz-accent-2` (light or dark as they are now). Frame styles use those. A later token
   change then moves every tool with no further work. Keep the message small, validated and origin-checked as the existing ones are.
2. **Superset (the supported way is its theme tokens, `THEME_DEFAULT` and `THEME_DARK` in `deploy/superset/superset_config.py`):** set colours, radius,
   font and the navbar from the same values, so primary buttons, tabs, cards, tables, the top bar and charts' text read as the console does. Anything the
   tokens cannot reach goes in the door's small injected stylesheet. Dashboards' chart colour palettes stay (data colours), but the chrome is ours.
3. **MLflow** (it has no theme setting; our door rewrites its generated CSS, see `DARK_FIX` in `ai/mlflow/door.rs`): replace the hue-rotation with
   role-based mapping: text links and breadcrumbs the accent at readable contrast, selected and hover tints a quiet neutral or a 12% accent, buttons
   per the console's rules, surfaces, header rows, left nav and borders the console's. Keep MLflow's chart and run-colour dots.
4. **Airflow's frame and the console's own screens:** apply the same checks; fix what stands out (the console pages are the reference, so change a
   console component only where it is plainly inconsistent with the tokens).
5. **Prove it:** `scripts/frame-contrast.mjs`: Playwright signs in as ana on your own server, opens (light and dark) Catalog, MLflow Experiments / Runs
   / Registry, Superset Home / a dashboard / SQL Lab / a chart's Explore, and Airflow Pipelines, and for the main text, link, button and selected
   states measures contrast against the background and fails under 4.5:1 (3:1 for large text and icons). Put before and after screenshots in
   `notes/ag-uniform-look/` and the script's table in the handoff.

## Done means
`pnpm exec tsc --noEmit`, `pnpm test`, focused Rust tests and clippy for what you touch, the contrast script green, `git grep` shows no new hard-coded
hex colours in the door scripts except as fallbacks. Handoff `notes/ag-uniform-look-handoff.md` with what you checked and what you could not.
Short commit subjects, no trailers; do not push or merge.

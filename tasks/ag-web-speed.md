# Console speed settings (Antigravity, branch task/web-speed)

## Goal
The console loads less JavaScript at first and long screens stay smooth. The same three settings go into every Loamz web app (Agents, Data, Chat), so they behave alike. No screen changes.

## You own these paths
- `web/vite.config.ts`, `web/package.json`, `web/src/main.tsx`, the route table in `web/src/`, the list components you virtualize, `web/scripts/check-size.mjs`, the web job in `.github/workflows/`.

## Deliverables
1. **React Compiler.** Add `babel-plugin-react-compiler` (official, from the React team) through `@vitejs/plugin-react`, following react.dev's guide for Vite. Fix what its ESLint rule reports at the cause; do not switch rules off.
2. **Load each screen when it is opened.** Screens are `React.lazy`. CodeMirror and other large libraries used by one screen load with it.
3. **Long lists.** Lists that can grow past about 200 rows (catalog objects, runs, pipeline runs, audit, people) render with `@tanstack/react-virtual` (popular, MIT). Name each list you changed in the handoff; leave short lists alone.
4. **A size budget in CI.** `web/scripts/check-size.mjs` (Node built-ins only) reads `dist/index.html`, adds up the gzip size of the scripts and `modulepreload` links it loads first, and fails above a budget: the measured size after this change plus 10%. Run it after the web build in CI.
5. Same React and Vite versions as the Agents console (React 19.3.x, Vite's current major); update `@vitejs/plugin-react` with it.

## Out of scope
Anything on the server. Any change to how a screen looks.

## Done when
- `cd web && pnpm exec tsc --noEmit && pnpm test && pnpm build && node scripts/check-size.mjs` passes, then `scripts/e2e-run.sh` once at the end.
- The handoff gives the first-download size before and after, and the slowest screen's render time in the React profiler before and after.

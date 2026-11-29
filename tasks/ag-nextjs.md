# Brief for Antigravity: the web apps move from Vite to Next.js

Owner decision (2026-11-29): everything is Rust on the server and Next.js in the browser. Today the Data console (`loamz-data/web`), the Agents console (`loamz-agents-console/web`, branch `task/agents-console`) and Loamz Chat's web app are React + Vite single-page apps.

## Scope and order
1. **Agents console first** (smallest, came from a Next.js app): `loamz-agents/web` becomes a Next.js app (App Router, TypeScript, Tailwind). Keep the framed protocol (`agents-ready` / `agents-token`, `hosts.ts` allow-list, tokens from the host for colours), the standalone Keycloak sign-in (`oidc.ts`), and the look measured this session (48px header, 32px rows, 18px icons, collapsed strip 48px, the host's surfaces).
2. Loamz Chat web, then the Data console (about 150 screens and components, moved route by route behind the same URLs).

## Rules
- **Static export first** (`output: "export"`): the Rust servers keep serving files, no Node process in production, the wildcard workspace sites and `/relay` sign-in keep working (`web/src/site.ts`). Server rendering only for the public product page, and only if it earns its place.
- One design system (`web/src/design`, synced by `sync-design.sh`); move it into a shared package rather than copying more.
- Types from the specs: generate TypeScript types with `openapi-typescript` from `specs/data/v1/openapi.yaml` (and the Agents spec) so the UI and the SDKs share one contract; stop hand-writing `api.ts` types as areas get typed (see `tasks/cx-data-openapi.md`).
- Never change the look while moving: screenshots before and after in light and dark must match; the shell rules in `notes/` and memory `uniform-shell-ui` apply (icon size, hover, three surface colours, both states).
- Gate for each app: `tsc`, unit tests, and `scripts/e2e-run.sh` (26 steps) green; the Agents console also its 10 unit tests and the framed measurements (toggle at 24,24; rows 34px apart).
- Open source first; no new UI library without a reason in the handoff note. Write `notes/ag-nextjs-handoff.md`.

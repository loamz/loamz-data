# AI console integration handoff

- Integrated `task/ag-gateway-pages`, `task/ag-agents-page`, `task/ag-serving-features-pages`, and `task/ag-knowledge-pages` on `task/ai-console`.
- Internal navigation and sidebar links preserve `?mock=1`; the Agents console uses `/ai/agents` because `/agents` is the existing development API proxy.
- Each item's todo and handoff remain the source of truth for unfinished work. Gateway acceptance requires the gateway and fake provider; the real Agents trigger API must first be scoped to the workspace and stop returning webhook secrets. Serving/features and knowledge details need the missing server contracts and live integration. Mock data is transient and does not prove authorization.
- Individual item branches exercised mock screens in Chromium at phone and desktop sizes in light and dark. Some previews used a fallback font and mocked workspace sign-in. The combined branch has not been exercised end to end against live services.
- On the integrated tree, TypeScript, 120 Vitest tests and Vite production build passed using the installed binaries. Vite reported a large-chunk warning. Full-check and the real-stack e2e were not run: the server halves are not present, Docker is inaccessible in the sandbox, and full-check's cleanup drops test databases that parallel developers may be using.

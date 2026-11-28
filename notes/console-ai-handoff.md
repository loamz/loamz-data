# Handoff: AI Console Pages Against Real Server (`task/console-ai`)

## Summary of Fixes
1. **AI Gateway (`web/src/screens/gateway/Gateway.tsx`)**:
   - Separated initial load `error` from `mutateError` so a failed mutation (such as 503 when KEK is not configured on the host) displays an inline alert without unmounting all `<Tabs>`.
   - Added an endpoint `kind` selector (`chat` / `embedding`) to the Create endpoint dialog instead of hardcoding `chat`.
2. **Serving & Features (`web/src/screens/serving/Serving.tsx`, `web/src/screens/features/Features.tsx`)**:
   - Server endpoints (`/serving`, `/features`, `kind=feature_view`) do not exist on the server yet (404 / 400). Replaced broken creation/list calls with `"Model serving is not available yet"` and `"Feature store is not available yet"` showing nothing invented.
3. **Agents (`web/src/screens/agents/Agents.tsx`)**:
   - Updated the disconnected state to `"Loamz Agents is not available yet"` when `VITE_AGENTS_URL` is unset, showing nothing invented.

## Verification Table (`http://127.0.0.1:8020` via temporary Vite on port 5181)

| Page | Action | Status | Notes |
|---|---|---|---|
| **AI Gateway** | Load admin tabs (Endpoints, Keys, Access, Usage, Budgets, Traces) | Works | All 6 tabs load cleanly |
| **AI Gateway** | Create & delete budget (`PUT /gateway/budgets`, `DELETE /gateway/budgets/{id}`) | Works | Created `$25` workspace budget and deleted it |
| **AI Gateway** | Add key (`POST /gateway/secrets`) | Works (with inline error on 503) | Tabs remain visible on response/error |
| **AI Gateway** | Endpoints, Access, Usage, Traces live traffic | Not checked | No provider key / LLM calls made on dev host |
| **Playground** | Load page | Works | Clean empty state (`No chat endpoints are available to you`) |
| **Playground** | Send chat / compare / tool calling | Not checked | No chat endpoint configured (requires live provider key) |
| **Knowledge** | List page & Create dialog | Works | Loads schemas, volumes, tables, models cleanly |
| **Knowledge** | Create KB, Index, Search, Outline, Section | Not checked | Not executed end-to-end against a seeded document volume |
| **Agents** | Load page | Not available yet | `VITE_AGENTS_URL` not set; shows `"Loamz Agents is not available yet"` |
| **Serving** | Load page | Not available yet | Server has no `/serving` routes (404); shows `"Model serving is not available yet"` |
| **Features** | Load page | Not available yet | Server has no `feature_view` / `/features` routes (400/404); shows `"Feature store is not available yet"` |

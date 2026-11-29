# What is left (2026-11-29)

## To commit (the owner says "commit"; my last commit command was blocked)
- `loamz-data`: second sidebars tinted off the first, one source for the three shell colours (`--shell-side`, `--shell-side2`, `--background`, sent to frames by `readFrameTokens`), no line between sidebars (also MLflow's), collapsed strips on one grid, Pipelines moved into the top group, MLflow sidebar takes the second-sidebar colour (Rust: `door.rs`, `tool_door.rs`).
- `loamz-agents` branch `task/agents-console`: Chat's collapsed strip built from the design's own `SidebarItem`; colours and hover taken from the host.

## Pushes (the owner does these)
- `loamz-data` is about 14 commits ahead, `loamz-deploy` 2. Scan the diff before pushing (`/tmp/claude-1000/scan.py`; check the OpenAI key is not in it).
- `task/agents-console` is not merged: merging and pushing it makes the console and its 37-commit history public (scan found no secrets).

## Interface
- Check by eye: Chat strip and open state in light and dark (colours changed after the last look); Catalog tree still hides fully when collapsed (owner chose this).
- Badges: no count badge exists in the host sidebars yet; the Chat strip has its own pill. Make one badge when the first count appears (Approvals).
- Icons in the Catalog tree are 14 to 16px, the sidebars' are 18px.
- MLflow's inner spacing (the box inside its pages) still has its own gaps.
- Loamz Chat (the private app) still keeps its own copy of the console and does not frame the new one.

## Not tested for real
- An agent answering from a real table inside its catalog limit and tenant rows (click "Allow Agents to read it", `in_group(tenant)`).
- "Keep ingesting", "Schedule" on a file, and the new pipeline step kinds (`ingest_files`, `maintenance`, `job`) on real compute.
- Chat console: files, voice, marketplace, tool approvals, and sign-in without a frame.
- Customer SSO (a second Keycloak realm stands in).
- Browser test `scripts/e2e-run.sh` after all the layout commits (last full pass 26/26 was before them; `tsc` and the unit tests pass).

## Product
- Serve the Agents web app in deployment (nothing serves it yet); no deployment now by decision.
- CI is red on GitHub for Data and Agents.
- Rotate the Spotify client secret that sits in old public history (`ui/substrate-ui/OAUTH_SETUP.md`, commit `5bbc0a36`).
- Roadmap: evaluation datasets, storage grants, S3 import, data quality, security review, a user-journey console; a starter-template gallery for agents (suggestion).
- Later: loamz.com on an Oracle free VM, then a VPS.

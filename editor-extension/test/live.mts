// A check against a running dev server, not part of the unit tests: LOAMZ_URL, LOAMZ_WORKSPACE and LOAMZ_TOKEN_FILE name the server.
//   pnpm exec esbuild test/live.mts --bundle --platform=node --format=esm --outfile=/tmp/live.mjs && node /tmp/live.mjs
import { readFileSync } from "node:fs";
import { CatalogCache } from "../src/catalogCache";
import { LoamzClient } from "../src/client";
import { contextAt } from "../src/sqlContext";

const env = process.env;
const cfg = { baseUrl: env.LOAMZ_URL ?? "http://127.0.0.1:8020", workspace: env.LOAMZ_WORKSPACE ?? "" };
const tokenFile = env.LOAMZ_TOKEN_FILE ?? "";
const c = new LoamzClient(cfg, { readToken: () => readFileSync(tokenFile, "utf8") });

const comps = await c.computeTargets();
console.log("compute:", comps.map((x) => `${x.name}:${x.kind}:${x.online}`));
const run = await c.runStatement("SELECT count(*) AS n FROM nyc.main.trips", { limit: 10, target: comps[0]?.id });
console.log("sql:", run.state, JSON.stringify(run.result?.rows));
const cache = new CatalogCache({ list: (p) => c.list(p), columns: (id) => c.tableColumns(id), now: () => Date.now() });
const ctx = contextAt("select fa from nyc.main.trips", 9);
console.log("columns for 'fa':", ctx ? (await cache.namesFor(ctx)).map((n) => `${n.name}:${n.detail}`) : "no context");
console.log("tables:", (await cache.tables("nyc", "main")).map((n) => n.name));
console.log("runs:", (await c.runs({ limit: 3 })).map((r) => `${r.title}:${r.state}`));
console.log("search:", (await c.search("trips")).map((h) => h.path));
try {
  await new LoamzClient(cfg, { readToken: () => "bad" }).computeTargets();
} catch (e) {
  console.log("bad token ->", (e as Error).name);
}

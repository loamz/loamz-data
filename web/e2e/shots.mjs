/* Screenshots of every console screen with the development sample data (scripts/dev-sample.py), for judging the design.
 *   node web/e2e/shots.mjs <out dir> [person]      needs scripts/dev.sh running; signs in as ana by default (or bob) with the development password */
import fs from "node:fs";
import path from "node:path";
import { chromium } from "playwright";

const out = process.argv[2] || ".dev/shots";
const who = process.argv[3] || "ana";
const ROOT = path.resolve(import.meta.dirname, "../..");
const accounts = JSON.parse(fs.readFileSync(path.join(ROOT, ".dev/accounts.json"), "utf-8"));
fs.mkdirSync(out, { recursive: true });
const SITE = "http://localhost:5180";
const browser = await chromium.launch({ headless: true });
const page = await (await browser.newContext({ viewport: { width: 1440, height: 900 } })).newPage();
const shot = async (name) => {
  await page.waitForTimeout(1200);
  await page.screenshot({ path: path.join(out, `${name}.png`) });
  console.log("shot", name);
};

await page.goto(SITE);
await page.getByRole("button", { name: "Sign in" }).first().click();
await page.waitForSelector("input[name=username]", { timeout: 20000 });
await page.fill("input[name=username]", who);
if ((await page.locator("input[name=password]").count()) === 0) {
  await page.click("input[type=submit], button[type=submit]");
  await page.waitForSelector("input[name=password]", { timeout: 10000 });
}
await page.fill("input[name=password]", accounts[who].password);
await page.click("input[type=submit], button[type=submit]");
await page.waitForURL(`${SITE}/**`, { timeout: 30000 });
await page.waitForTimeout(2500);
await shot("00-home");
await page.getByRole("button", { name: /Main/ }).first().click();
await page.waitForURL(/w-[0-9a-f-]+\.localhost:5180/, { timeout: 30000 });
const origin = new URL(page.url()).origin;
const ws = origin.match(/w-([0-9a-f-]+)\./)[1];
await page.waitForTimeout(2500);

const get = (p) => page.evaluate(async ([ws, p]) => {
  const tok = JSON.parse(sessionStorage.getItem("loamz-data-session") || "null")?.access;
  const r = await fetch(`/api/v1/workspaces/${ws}${p}`, { headers: tok ? { Authorization: `Bearer ${tok}` } : {} });
  return r.ok ? r.json() : null;
}, [ws, p]);

const catalogs = (await get("/securables"))?.items ?? [];
const nyc = catalogs.find((c) => c.name === "nyc");
const nycMain = nyc ? ((await get(`/securables?parent_id=${nyc.id}`))?.items ?? []).find((s) => s.name === "main") : null;
const trips = nycMain ? ((await get(`/securables?parent_id=${nycMain.id}`))?.items ?? []).find((t) => t.name === "trips") : null;
const runs = (await get("/runs"))?.items ?? [];
const failed = runs.find((r) => r.state === "failed");
const ok = runs.find((r) => r.state === "succeeded");
const schedules = (await get("/schedules"))?.items ?? [];
const sch = schedules[0];
const experiments = (await get(`/securables?parent_id=${nycMain?.id}`))?.items?.filter((s) => s.kind === "experiment") ?? [];

const pages = [
  ["01-workspace-overview", "/"],
  ["02-catalog", "/catalog"],
  ...(nyc ? [["03-catalog-nyc", `/catalog/${nyc.id}`]] : []),
  ...(trips ? [["04-table-trips", `/catalog/${trips.id}`]] : []),
  ["05-files", "/workspace"],
  ["06-sql", "/sql"],
  ["07-queries", "/queries"],
  ["08-history", "/history"],
  ["09-jobs", "/jobs"],
  ["10-runs", "/runs"],
  ...(ok ? [["11-run-ok", `/runs/${ok.id}`]] : []),
  ...(failed ? [["12-run-failed", `/runs/${failed.id}`]] : []),
  ...(sch ? [["13-job-detail", `/jobs/${sch.id}`]] : []),
  ["14-experiments", "/experiments"],
  ...(experiments[0] ? [["15-experiment", `/mlflow/experiments/${experiments[0].id}`]] : []),
  ["16-models", "/models"],
  ["17-prompts", "/prompts"],
  ["18-functions", "/functions"],
  ["19-compute", "/compute"],
  ["20-settings-members", "/settings/members"],
  ["21-settings-workspace", "/settings/workspace"],
];
for (const [name, route] of pages) {
  await page.goto(origin + route);
  await shot(name);
}
// Journeys that need clicking: an analyst runs a query; someone asks who can see a table.
await page.goto(origin + "/sql");
await page.waitForSelector(".cm-content", { timeout: 20000 });
await page.locator(".cm-content").first().click();
await page.keyboard.press("Control+A");
await page.keyboard.type("SELECT round(distance) AS miles, count(*) AS trips, round(avg(fare), 2) AS avg_fare FROM nyc.main.trips GROUP BY 1 ORDER BY 1");
await page.getByRole("button", { name: "Run", exact: true }).first().click();
await page.waitForSelector("tbody tr", { timeout: 60000 }).catch(() => {});
await shot("22-sql-result");
if (trips) {
  await page.goto(`${origin}/catalog/${trips.id}`);
  await page.getByRole("tab", { name: "Permissions" }).click().catch(() => page.getByText("Permissions").first().click());
  await shot("23-table-permissions");
  await page.getByRole("tab", { name: "Sample data" }).click().catch(() => page.getByText("Sample data").first().click());
  await shot("24-table-sample");
}
await browser.close();

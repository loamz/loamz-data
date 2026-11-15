// Browser smoke for opt-in serving and feature previews; no real service is contacted.
import assert from "node:assert/strict";
import { chromium } from "playwright";
import { realpathSync } from "node:fs";
import { createServer } from "vite";

const ws = "00000000-0000-0000-0000-000000000001";
const errors = [];
const server = await createServer({ server: { host: "127.0.0.1", port: 0, strictPort: true, fs: { allow: [process.cwd(), realpathSync("node_modules")] } } });
await server.listen();
const port = server.httpServer.address().port;
let browser;
try {
  browser = await chromium.launch({ headless: true, ...(process.env.CHROME_PATH ? { executablePath: process.env.CHROME_PATH } : {}) });
  const page = await browser.newPage();
  page.on("pageerror", (error) => errors.push(error.message));
  await page.addInitScript(() => sessionStorage.setItem("loamz-data-session", JSON.stringify({ access: "fixture-token", expires: Date.now() + 3600000 })));
  await page.route("**/api/v1/**", async (route) => {
    const path = new URL(route.request().url()).pathname;
    if (path !== "/api/v1/me") { errors.push(`Unexpected API request: ${path}`); await route.fulfill({ status: 404, json: {} }); return; }
    await route.fulfill({ json: { subject: "ana", name: "Ana", email: "ana@example.test", kind: "person", groups: [], agent: null, orgs: [], workspaces: [{ id: ws, name: "Main", org_id: "acme", org_alias: "acme", admin: true }] } });
  });
  const origin = `http://w-${ws}.localhost:${port}`;
  for (const [width, height, size] of [[1360, 820, "desktop"], [375, 812, "phone"]]) {
    await page.setViewportSize({ width, height });
    for (const theme of ["light", "dark"]) {
      for (const [path, heading] of [["/serving", "Serving"], ["/serving/preview-endpoint", "sales.main.forecast"], ["/features", "Features"], ["/features/preview-features", "sales.main.customer_features"]]) {
        await page.goto(`${origin}${path}?mock=1`);
        await page.evaluate((value) => { document.documentElement.classList.toggle("dark", value === "dark"); }, theme);
        await page.getByRole("heading", { name: heading, exact: true }).waitFor();
        assert.ok(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth), `${size} ${theme} ${path} overflows viewport`);
        if (process.env.LOAMZ_SCREENSHOTS && path === "/features/preview-features") await page.screenshot({ path: `${process.env.LOAMZ_SCREENSHOTS}/features-${size}-${theme}.png` });
      }
      for (const tab of ["Source", "Materialization", "Preview", "Permissions", "Lineage"]) {
        await page.getByRole("tab", { name: tab, exact: true }).click();
        if (tab === "Permissions") {
          await page.getByText("Preview only. Changes here do not grant access.").waitFor();
          await page.getByRole("textbox", { name: "Person or group" }).fill("Preview user");
          await page.getByRole("button", { name: "Add", exact: true }).click();
          await page.getByText("Preview user", { exact: true }).waitFor();
        }
      }
      await page.goto(`${origin}/serving/preview-endpoint?mock=1`);
      await page.getByRole("heading", { name: "sales.main.forecast", exact: true }).waitFor();
      await page.getByRole("button", { name: "Send", exact: true }).click();
      await page.getByText(/predictions/).waitFor();
      for (const tab of ["Logs", "Usage", "Permissions"]) await page.getByRole("tab", { name: tab, exact: true }).click();
      await page.getByText("Preview only. Changes here do not grant access.").waitFor();
      for (const [path, action, title] of [["/serving", "Create endpoint", "Create serving endpoint"], ["/features", "Create feature view", "Create feature view"]]) {
        await page.goto(`${origin}${path}?mock=1`);
        await page.getByRole("button", { name: action, exact: true }).click();
        await page.getByRole("dialog", { name: title }).waitFor();
        assert.ok(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth), `${size} ${theme} ${path} dialog overflows viewport`);
      }
      console.log(`${size} ${theme}: lists, details, tabs and creation dialogs passed`);
    }
  }
  assert.deepEqual(errors, []);
} finally {
  await browser?.close();
  await server.close();
}

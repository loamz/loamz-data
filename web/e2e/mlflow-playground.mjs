// Drives MLflow's own Playground in the framed page (served by the Data server's door at `m-<ws>.localhost`), as one person. Started by
// scripts/mlflow-playground-smoke.py, which gives it a one-time ticket (the same one the console's frame redeems), and prints one JSON line.
//   PLAYGROUND_MODE=discover  records every request the page makes (method, path, body, status) for the Playground and the Query box
//   PLAYGROUND_MODE=chat      sends PROMPT in the Playground and reports the answer shown and how the call ended
//   PLAYGROUND_MODE=query     opens the endpoint page and reports what the Playground's endpoint list offered
import { chromium } from "playwright";
import fs from "node:fs";

const { ORIGIN, WS, TICKET, EXPERIMENT, PLAYGROUND_MODE: mode, PROMPT = "hello from the playground", OUT = "" } = process.env;
const seen = [];
const browser = await chromium.launch({ headless: true, ...(process.env.CHROME_PATH ? { executablePath: process.env.CHROME_PATH } : {}) });
try {
  const page = await browser.newPage({ viewport: { width: 1400, height: 900 } });
  page.on("response", async (res) => {
    const url = new URL(res.url());
    if (!url.pathname.startsWith("/mlflow-ui/") || url.pathname.startsWith("/mlflow-ui/static-files/")) return;
    const req = res.request();
    let body = "";
    try { body = (await res.text()).slice(0, 600); } catch { /* a redirect has no body */ }
    seen.push({ method: req.method(), path: url.pathname.replace("/mlflow-ui/", "") + url.search, status: res.status(), request: (req.postData() ?? "").slice(0, 600), response: body });
  });
  page.on("console", (m) => m.type() === "error" && seen.push({ console: m.text().slice(0, 300) }));
  page.on("pageerror", (e) => seen.push({ pageerror: e.message.slice(0, 300) }));
  page.on("requestfailed", (r) => seen.push({ failed: r.url().slice(-120), why: r.failure()?.errorText }));
  await page.goto(`${ORIGIN}/mlflow-ui/exchange?ticket=${TICKET}&dark=false`, { waitUntil: "domcontentloaded" });
  await page.waitForTimeout(3000);
  const shot = (name) => OUT && page.screenshot({ path: `${OUT}/${name}.png` });
  await page.goto(`${ORIGIN}/mlflow-ui/#/experiments/${EXPERIMENT}/playground?workspace=${WS}`, { waitUntil: "domcontentloaded" });
  await page.waitForTimeout(3000);
  await page.waitForTimeout(1500);
  await shot("playground-1");
  if (OUT) {
    fs.writeFileSync(`${OUT}/playground-1.txt`, await page.locator("body").innerText());
    const controls = await page.evaluate(() => [...document.querySelectorAll("button,[role=combobox],textarea,input,a[href]")].map((e) => `${e.tagName} ${e.getAttribute("role") ?? ""} ${e.getAttribute("data-component-id") ?? ""} ${e.getAttribute("placeholder") ?? ""} ${(e.textContent ?? "").trim().slice(0, 40)} ${e.getAttribute("href") ?? ""}`));
    fs.writeFileSync(`${OUT}/controls-1.txt`, controls.join("\n"));
  }
  const controls = async (name) => {
    if (!OUT) return;
    fs.writeFileSync(`${OUT}/${name}.txt`, await page.locator("body").innerText());
    const list = await page.evaluate(() => [...document.querySelectorAll("button,[role=combobox],[role=option],textarea,input")].map((e) => `${e.tagName} ${e.getAttribute("role") ?? ""} ${e.getAttribute("data-component-id") ?? ""} ${e.getAttribute("placeholder") ?? ""} ${(e.textContent ?? "").trim().slice(0, 40)}`));
    fs.writeFileSync(`${OUT}/${name}-controls.txt`, list.join("\n"));
    await shot(name);
  };
  if (mode === "discover") {
    // 1. the Playground: pick the endpoint, type, submit
    await page.locator("button[role=combobox]", { hasText: "Select an endpoint" }).click();
    await page.waitForTimeout(500);
    await controls("pg-open");
    await page.getByRole("option", { name: /assistant/ }).first().click();
    await page.locator('[data-component-id="mlflow.playground.prompt_input.content"]').fill(PROMPT);
    await page.locator('[data-component-id="mlflow.playground.submit"]').click();
    await page.waitForTimeout(8000);
    await controls("pg-sent");
    // 2. the endpoint's own page and its Query box
    const id = seen.find((r) => r.path?.includes("gateway/endpoints/list"))?.response.match(/"endpoint_id":"([^"]+)"/)?.[1];
    await page.goto(`${ORIGIN}/mlflow-ui/#/gateway/endpoints/${id}?workspace=${WS}`, { waitUntil: "domcontentloaded" });
    await page.waitForTimeout(8000);
    await controls("ep-page");
    const tryIt = page.getByRole("button", { name: "Try in Browser" });
    if (await tryIt.count()) {
      await tryIt.click();
      await page.waitForTimeout(1000);
      await controls("ep-try");
      const send = page.getByRole("button", { name: /Send request/ });
      if (await send.count()) {
        await send.click();
        await page.waitForTimeout(4000);
        await controls("ep-sent");
      }
    }
  }
  console.log(JSON.stringify({ mode, seen }));
} finally {
  await browser.close();
}

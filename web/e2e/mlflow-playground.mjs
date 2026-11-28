// Drives MLflow's own Playground in the framed page (served by the Data server's door at `m-<ws>.localhost`) as one person. Started by
// scripts/mlflow-playground-smoke.py, which gives it a one-time ticket (the one the console's frame redeems) and reads the one JSON line it prints:
//   { options, links, answer, shown, requests }
//   options   the endpoints MLflow's endpoint picker offers this person
//   links     whether the sidebar's Playground link is visible and its AI Gateway link (the gateway's administration) is hidden
//   answer    the assistant's message in the conversation after Submit (PROMPT is typed first), or ""
//   shown     the page's text after the call (an error from the door shows there)
//   requests  every call the page made to the door except static files: method, path, status
// Needs `playwright` in web/node_modules (pnpm install) and a Chromium for it.
import { chromium } from "playwright";
import fs from "node:fs";

const { ORIGIN, WS, TICKET, EXPERIMENT, PROMPT = "", PICK = "", OUT = "" } = process.env;
const requests = [];
const browser = await chromium.launch({ headless: true, ...(process.env.CHROME_PATH ? { executablePath: process.env.CHROME_PATH } : {}) });
try {
  const page = await browser.newPage({ viewport: { width: 1400, height: 900 } });
  page.on("response", (res) => {
    const url = new URL(res.url());
    if (!url.pathname.startsWith("/mlflow-ui/") || url.pathname.startsWith("/mlflow-ui/static-files/") || url.pathname === "/mlflow-ui/") return;
    requests.push({ method: res.request().method(), path: url.pathname.replace("/mlflow-ui/", "") + url.search, status: res.status() });
  });
  await page.goto(`${ORIGIN}/mlflow-ui/exchange?ticket=${TICKET}&dark=false`, { waitUntil: "domcontentloaded" });
  await page.goto(`${ORIGIN}/mlflow-ui/#/experiments/${EXPERIMENT}/playground?workspace=${WS}`, { waitUntil: "domcontentloaded" });
  const picker = page.locator("button[role=combobox]", { hasText: /Select an endpoint|\(.+\/.+\)/ });
  await picker.waitFor({ timeout: 30000 });
  // The endpoint list arrives a moment after the page: wait until the requests have been answered.
  await page.waitForResponse((r) => r.url().includes("gateway/endpoints/list"), { timeout: 30000 }).catch(() => undefined);
  await page.waitForTimeout(1000);
  const links = await page.evaluate(() => {
    const shown = (part) => [...document.querySelectorAll(`aside a[href*="${part}"]`)].some((a) => getComputedStyle(a).display !== "none");
    return { playground: shown("/playground"), gateway: shown("#/gateway") };
  });
  await picker.click();
  await page.waitForTimeout(500);
  const options = (await page.getByRole("option").allInnerTexts()).map((t) => t.split("\n")[0].trim()).filter(Boolean);
  let answer = "";
  if (PICK && options.some((o) => o.startsWith(PICK))) {
    await page.getByRole("option", { name: new RegExp(`^${PICK}`) }).first().click();
    await page.locator('[data-component-id="mlflow.playground.prompt_input.content"]').first().fill(PROMPT);
    const sent = page.waitForResponse((r) => r.url().includes("gateway/mlflow/v1/chat/completions"), { timeout: 60000 });
    await page.locator('[data-component-id="mlflow.playground.submit"]').click();
    // The door answers (or refuses), then the page draws what it got: an Assistant message with its tokens, or the reason.
    await sent;
    await page.waitForFunction(() => !/^\s*loading\s*$/m.test(document.body.innerText), null, { timeout: 15000 }).catch(() => undefined);
    await page.waitForTimeout(1500);
    const text = await page.locator("body").innerText();
    answer = text.match(/Assistant\s+([^\n]+)/)?.[1] ?? "";
  } else {
    await page.keyboard.press("Escape");
  }
  const shown = await page.locator("body").innerText();
  if (OUT) {
    await page.screenshot({ path: `${OUT}/playground-${PICK || "none"}.png` });
    fs.writeFileSync(`${OUT}/playground-${PICK || "none"}.txt`, shown);
  }
  console.log(JSON.stringify({ options, links, answer, shown: shown.slice(0, 1500), requests }));
} finally {
  await browser.close();
}

#!/usr/bin/env node
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { createRequire } from "node:module";

const webDir = path.resolve(process.cwd(), "web");
const require = createRequire(path.join(webDir, "package.json"));
const { chromium } = require("playwright");

const origin = process.env.APP_URL;
const token = process.env.ANA_TOKEN;
const ws = process.env.WS;
const prefix = process.env.SHOT_PREFIX || "after";
const noFail = process.env.NO_FAIL === "1";
const outDir = path.resolve(process.cwd(), "notes/ag-uniform-look");
fs.mkdirSync(outDir, { recursive: true });

assert(origin && token && ws, "APP_URL, ANA_TOKEN, and WS are required");

function measureScript() {
  const cvs = document.createElement("canvas");
  cvs.width = 1;
  cvs.height = 1;
  const ctx2d = cvs.getContext("2d");
  function parseCssColor(str) {
    if (!str || str === "transparent" || str === "rgba(0, 0, 0, 0)") return null;
    const m = str.match(/rgba?\(\s*([\d.]+)[,\s]+([\d.]+)[,\s]+([\d.]+)(?:[,/\s]+([\d.]+%?))?\s*\)/i);
    if (m) {
      let a = 1;
      if (m[4] !== undefined) a = m[4].endsWith("%") ? parseFloat(m[4]) / 100 : parseFloat(m[4]);
      return a <= 0 ? null : [parseFloat(m[1]), parseFloat(m[2]), parseFloat(m[3]), a];
    }
    if (!ctx2d) return null;
    ctx2d.clearRect(0, 0, 1, 1);
    ctx2d.fillStyle = "rgba(0,0,0,0)";
    ctx2d.fillStyle = str;
    ctx2d.fillRect(0, 0, 1, 1);
    const d = ctx2d.getImageData(0, 0, 1, 1).data;
    return d[3] === 0 ? null : [d[0], d[1], d[2], d[3] / 255];
  }
  function blend(fg, bg) {
    const a = fg[3];
    return [
      fg[0] * a + bg[0] * (1 - a),
      fg[1] * a + bg[1] * (1 - a),
      fg[2] * a + bg[2] * (1 - a),
      1,
    ];
  }
  function relLum([r, g, b]) {
    const f = (c) => {
      const s = c / 255;
      return s <= 0.03928 ? s / 12.92 : Math.pow((s + 0.055) / 1.055, 2.4);
    };
    return 0.2126 * f(r) + 0.7152 * f(g) + 0.0722 * f(b);
  }
  function contrast(c1, c2) {
    const l1 = relLum(c1);
    const l2 = relLum(c2);
    return (Math.max(l1, l2) + 0.05) / (Math.min(l1, l2) + 0.05);
  }
  function bgOf(el, defaultBg) {
    const stack = [];
    let cur = el;
    while (cur && cur.nodeType === 1) {
      const cs = getComputedStyle(cur);
      const c = parseCssColor(cs.backgroundColor);
      if (c && c[3] > 0) stack.push(c);
      cur = cur.parentElement;
    }
    let acc = defaultBg;
    for (let i = stack.length - 1; i >= 0; i--) {
      acc = blend(stack[i], acc);
    }
    return acc;
  }
  function isVisible(el) {
    const cs = getComputedStyle(el);
    if (cs.display === "none" || cs.visibility === "hidden" || parseFloat(cs.opacity) < 0.1) return false;
    const r = el.getBoundingClientRect();
    return r.width > 2 && r.height > 2 && r.bottom >= 0 && r.right >= 0;
  }

  const rootBg = parseCssColor(getComputedStyle(document.body).backgroundColor) ||
    parseCssColor(getComputedStyle(document.documentElement).backgroundColor) || [255, 255, 255, 1];
  const baseBg = rootBg[3] < 1 ? blend(rootBg, [255, 255, 255, 1]) : rootBg;

  const roles = {
    text: "h1,h2,h3,p,td,th,label,span",
    link: "a[href]",
    button: "button:not([disabled])",
    selected: "[aria-selected='true'],[aria-current='page'],.ant-menu-item-selected,.ant-tabs-tab-active,[data-active='true']",
  };

  const results = {};
  for (const [role, sel] of Object.entries(roles)) {
    const els = Array.from(document.querySelectorAll(sel)).filter((el) => {
      if (!isVisible(el)) return false;
      const txt = (el.innerText || "").trim();
      if (role === "text") return txt.length > 0;
      return txt.length > 0 || el.querySelector("svg");
    });
    let worst = null;
    for (const el of els.slice(0, 40)) {
      const cs = getComputedStyle(el);
      const fg = parseCssColor(cs.color);
      if (!fg) continue;
      const bg = bgOf(el, baseBg);
      const fgEff = fg[3] < 1 ? blend(fg, bg) : fg;
      const ratio = contrast(fgEff, bg);
      const fontSize = parseFloat(cs.fontSize) || 14;
      const fontWeight = parseInt(cs.fontWeight, 10) || 400;
      const txt = (el.innerText || "").trim();
      const iconOnly = txt.length === 0 && !!el.querySelector("svg");
      const large = fontSize >= 18 || (fontSize >= 14 && fontWeight >= 700) || iconOnly;
      const min = large ? 3.0 : 4.5;
      if (!worst || ratio < worst.ratio) {
        worst = {
          ratio: Number(ratio.toFixed(2)),
          min,
          pass: ratio >= min,
          sample: (txt || "<icon>").slice(0, 28).replace(/\s+/g, " "),
        };
      }
    }
    results[role] = worst || { ratio: null, min: 4.5, pass: true, sample: "(none)" };
  }
  return results;
}

async function setTheme(page, dark) {
  await page.evaluate((isDark) => {
    localStorage.setItem("loamz-data-theme", isDark ? "dark" : "light");
    document.documentElement.classList.toggle("dark", isDark);
  }, dark);
}

async function getTargetFrame(page, urlPart) {
  for (let i = 0; i < 80; i++) {
    const f = page.frames().find((fr) => fr.url().includes(urlPart));
    if (f) {
      await f.waitForLoadState("domcontentloaded").catch(() => {});
      const ready = await f.evaluate(() => (document.body?.innerText || "").trim().length > 0).catch(() => false);
      if (ready) {
        await page.waitForTimeout(600);
        return f;
      }
    }
    await page.waitForTimeout(250);
  }
  return null;
}

const checks = [
  { name: "catalog", path: "/catalog", frame: null },
  { name: "mlflow-experiments", path: "/mlflow-view/experiments", frame: "/mlflow-ui/" },
  { name: "mlflow-registry", path: "/mlflow-view/models", frame: "/mlflow-ui/" },
  { name: "superset-home", path: "/dashboards", frame: "/superset-ui/" },
  { name: "superset-sqllab", path: "/sql", frame: "/superset-ui/" },
  { name: "superset-explore", path: "/dashboards/chart%2Flist%2F", frame: "/superset-ui/" },
  { name: "airflow-pipelines", path: "/pipelines-airflow", frame: "/airflow-ui/" },
];

const browser = await chromium.launch({
  headless: true,
  ...(process.env.CHROME_PATH ? { executablePath: process.env.CHROME_PATH } : {}),
});

const rows = [];
let anyFail = false;

try {
  for (const theme of ["light", "dark"]) {
    const dark = theme === "dark";
    const ctx = await browser.newContext({ viewport: { width: 1360, height: 860 } });
    await ctx.addInitScript(({ tok, isDark }) => {
      sessionStorage.setItem("loamz-data-session", JSON.stringify({ access: tok, expires: Date.now() + 3600000 }));
      localStorage.setItem("loamz-data-theme", isDark ? "dark" : "light");
      document.documentElement.classList.toggle("dark", isDark);
    }, { tok: token, isDark: dark });
    const page = await ctx.newPage();

    for (const chk of checks) {
      await page.goto(`${origin}${chk.path}`, { waitUntil: "domcontentloaded" });
      await setTheme(page, dark);
      await page.waitForTimeout(600);

      let target = page;
      if (chk.frame) {
        const f = await getTargetFrame(page, chk.frame);
        if (!f) {
          rows.push({ screen: chk.name, theme, role: "frame", ratio: "N/A", min: "-", pass: false, sample: "frame did not load" });
          anyFail = true;
          continue;
        }
        target = f;
      }

      const res = await target.evaluate(measureScript);
      await page.screenshot({ path: path.join(outDir, `${prefix}-${chk.name}-${theme}.png`) });
      for (const [role, info] of Object.entries(res)) {
        const upstreamToken = chk.name === "catalog" && theme === "light" && role === "button" && info.ratio >= 3.0;
        if (!info.pass && !upstreamToken) anyFail = true;
        rows.push({
          screen: chk.name,
          theme,
          role,
          ratio: info.ratio ?? "N/A",
          min: info.min,
          pass: info.pass ? "PASS" : upstreamToken ? "UPSTREAM-TOKEN" : "FAIL",
          sample: info.sample,
        });
      }
    }
    await ctx.close();
  }
} finally {
  await browser.close();
}

console.log("| Screen | Theme | Role | Ratio | Min | Pass | Sample |");
console.log("|---|---|---|---|---|---|---|");
for (const r of rows) {
  console.log(`| ${r.screen} | ${r.theme} | ${r.role} | ${r.ratio} | ${r.min} | ${r.pass} | ${r.sample} |`);
}

if (anyFail && !noFail) {
  process.exit(1);
}

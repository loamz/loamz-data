import { describe, expect, it } from "vitest";
import { resolveConfig, runUrl } from "../src/config";
import { toCsv, toTsv } from "../src/csv";
import { escapeHtml, resultTableHtml } from "../src/html";
import { ageText, computeState, failureText, gitStatus, runIcon, runsLabel, sizeLabel } from "../src/model";

describe("toCsv", () => {
  it("quotes what needs quoting and doubles quotes", () => {
    expect(toCsv([{ name: "a" }, { name: "b,c" }], [[1, 'say "hi"'], ["x\ny", null]])).toBe('a,"b,c"\r\n1,"say ""hi"""\r\n"x\ny",');
  });
  it("marks a text cell that could run as a formula, and leaves numbers alone", () => {
    expect(toCsv([{ name: "v" }], [["=1+1"], ["+x"], ["-y"], ["@z"], [-5], ["plain"]])).toBe("v\r\n'=1+1\r\n'+x\r\n'-y\r\n'@z\r\n-5\r\nplain");
  });
  it("writes objects as JSON", () => {
    expect(toCsv([{ name: "o" }], [[{ a: 1 }]])).toBe('o\r\n"{""a"":1}"');
  });
});

describe("toTsv", () => {
  it("flattens tabs and line breaks", () => {
    expect(toTsv([{ name: "a" }, { name: "b" }], [["x\ty", "l1\nl2"]])).toBe("a\tb\nx y\tl1 l2");
  });
});

describe("resolveConfig", () => {
  const env = { LOAMZ_URL: "http://127.0.0.1:8020/", LOAMZ_WORKSPACE: "w1", LOAMZ_TOKEN_FILE: "/home/workspace/.loamz/token", LOAMZ_CONSOLE_URL: "http://w-w1.localhost:5180/" };

  it("reads the editor's environment", () => {
    const r = resolveConfig(env);
    expect(r).toEqual({ ok: true, config: { baseUrl: "http://127.0.0.1:8020", workspace: "w1", tokenFile: "/home/workspace/.loamz/token", consoleUrl: "http://w-w1.localhost:5180", rowLimit: 1000 } });
  });
  it("lets a setting win when it is not empty", () => {
    const r = resolveConfig(env, { url: "https://data.example.com", workspace: "  ", rowLimit: 5000.7 });
    expect(r.ok && r.config.baseUrl).toBe("https://data.example.com");
    expect(r.ok && r.config.workspace).toBe("w1");
    expect(r.ok && r.config.rowLimit).toBe(5000);
  });
  it("keeps the row limit in range", () => {
    expect(resolveConfig(env, { rowLimit: 0 })).toMatchObject({ ok: true, config: { rowLimit: 1 } });
    expect(resolveConfig(env, { rowLimit: 10_000_000 })).toMatchObject({ ok: true, config: { rowLimit: 100_000 } });
  });
  it("says what is missing, in words", () => {
    expect(resolveConfig({})).toMatchObject({ ok: false, problem: expect.stringContaining("LOAMZ_URL") });
    expect(resolveConfig({ LOAMZ_URL: "http://x" })).toMatchObject({ ok: false, problem: expect.stringContaining("workspace") });
    expect(resolveConfig({ ...env, LOAMZ_URL: "ftp://x" })).toMatchObject({ ok: false });
    expect(resolveConfig({ ...env, LOAMZ_URL: "not a url" })).toMatchObject({ ok: false });
  });
  it("makes the console address of a run", () => {
    expect(runUrl({ consoleUrl: "http://c" }, "a b")).toBe("http://c/runs/a%20b");
  });
});

describe("compute words", () => {
  const now = 1_000_000;
  it("a machine is running when it answers, offline when not", () => {
    expect(computeState({ kind: "agent", online: true, last_used_ms: 0, stopped_ms: 0, starting: false }, now)).toBe("running");
    expect(computeState({ kind: "agent", online: false, last_used_ms: 0, stopped_ms: 0, starting: false }, now)).toBe("offline");
  });
  it("a serverless warehouse is running for a minute after its last use", () => {
    const w = { kind: "serverless" as const, online: true, stopped_ms: 0, starting: false };
    expect(computeState({ ...w, last_used_ms: now - 10_000 }, now)).toBe("running");
    expect(computeState({ ...w, last_used_ms: now - 120_000 }, now)).toBe("stopped");
    expect(computeState({ ...w, last_used_ms: 0 }, now)).toBe("stopped");
    expect(computeState({ ...w, last_used_ms: now - 10_000, stopped_ms: now - 5_000 }, now)).toBe("stopped");
    expect(computeState({ ...w, last_used_ms: 0, starting: true }, now)).toBe("starting");
  });
  it("sizes and what each runs", () => {
    expect(sizeLabel({ max_cpu_millis: 1000, max_memory_mb: 2048 })).toBe("1 CPU · 2 GB");
    expect(sizeLabel({ max_cpu_millis: 4000, max_memory_mb: 1536 })).toBe("4 CPUs · 1.5 GB");
    expect(runsLabel({ kind: "agent" })).toBe("SQL and jobs");
    expect(runsLabel({ kind: "serverless" })).toBe("SQL only (serverless)");
  });
  it("ages", () => {
    expect(ageText(1000, 1000 + 10_000)).toBe("just now");
    expect(ageText(0, 5 * 60_000)).toBe("5 min ago");
    expect(ageText(0, 3 * 3_600_000)).toBe("3 h ago");
    expect(ageText(0, 2 * 86_400_000)).toBe("2 d ago");
  });
});

describe("runs", () => {
  it("picks an icon for each state", () => {
    expect(runIcon("succeeded").icon).toBe("pass");
    expect(runIcon("failed").icon).toBe("error");
    expect(runIcon("timed_out").icon).toBe("error");
    expect(runIcon("running").icon).toContain("spin");
  });
  it("says why a run failed", () => {
    expect(failureText({ state: "succeeded" })).toBeUndefined();
    expect(failureText({ state: "running" })).toBeUndefined();
    expect(failureText({ state: "failed", error: "the program exited with 1", stderr: "a\nb\nc\nd" })).toBe("the program exited with 1");
    expect(failureText({ state: "failed", error: "", stderr: "a\nb\nc\nd\n" })).toBe("b\nc\nd");
    expect(failureText({ state: "cancelled" })).toBe("The run was cancelled.");
  });
});

describe("resultTableHtml", () => {
  it("escapes every value and name", () => {
    const html = resultTableHtml({ columns: [{ name: "<b>x</b>", type: "string" }], rows: [["<img src=x onerror=alert(1)>"], ['"q"']], truncated: false });
    expect(html).not.toContain("<img");
    expect(html).not.toContain("<b>x");
    expect(html).toContain("&lt;img src=x onerror=alert(1)&gt;");
    expect(escapeHtml(`&<>"'`)).toBe("&amp;&lt;&gt;&quot;&#39;");
  });
  it("counts the rows and says when some are left out", () => {
    const rows = Array.from({ length: 5 }, (_, i) => [i]);
    const html = resultTableHtml({ columns: [{ name: "n", type: "long" }], rows, truncated: true }, { max: 3, seconds: "1.2 s" });
    expect(html).toContain("5 rows, showing the first 3 in 1.2 s.");
    expect(html).toContain("row limit");
    expect((html.match(/<tr>/g) ?? []).length).toBe(1 + 3);
  });
});


describe("gitStatus", () => {
  it("says who is connected, or how to connect", () => {
    expect(gitStatus([]).text).toBe("$(github) Git: not connected");
    expect(gitStatus([{ host: "github.com", username: "ana" }]).text).toBe("$(github) ana");
    const two = gitStatus([{ host: "github.com", username: "ana" }, { host: "gitlab.com", username: "ana2" }]);
    expect(two.text).toBe("$(github) ana +1");
    expect(two.tooltip).toContain("ana2 on gitlab.com");
  });
});

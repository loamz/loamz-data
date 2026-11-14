import { elapsedText } from "./clock";
import { IDLE_STOP_MS, computeState, sizeLabel } from "./computeState";
import { describe, expect, it } from "vitest";
import { readError } from "./api";
import { expiryOf } from "./auth";
import { cadenceToEnglish, cronToEnglish, intervalToEnglish, triggerDescription } from "./cron";
import { bytes, cellText, describe as say, parseTarget, shortTarget, toCsv, until, when } from "./format";
import { paginateRuns } from "./pagination";
import { isImportJob, last5Runs, parseImportJob, runsForSchedule } from "./jobRuns";
import { filterItems, paginateItems, sortItems } from "./listPatternUtils";
import { flattenSearchGroups, groupSearchResults } from "./searchUtils";
import { titleOf } from "./sqlTabs";
import { GROUPS, childKinds, getPrivilegeLabel, kindIcon, kindLabel, shortId, validName } from "./kinds";
import { hrefOf, parseRoute } from "./route";
import { relayTarget, siteOf } from "./site";
import { buildFileTree, fileLanguage, isCodeFile, joinPath, parentPath } from "./workspaceTreeUtils";
import {
  deriveDefaultTableName,
  formatIngestSchedule,
  inferFormat,
  parseTargetTable,
  validateIngestRequest,
} from "./ingestUtils";

const id = "c480ec64-2a04-4f53-8b8d-e7daffddbed9";

const WS = "6f1c1a52-0000-4000-8000-000000000001";

describe("sites", () => {
  it("tells a workspace's own site from the account site", () => {
    expect(siteOf("localhost:5180")).toEqual({ kind: "account", base: "localhost:5180" });
    expect(siteOf(`w-${WS}.localhost:5180`)).toEqual({ kind: "workspace", ws: WS, base: "localhost:5180" });
    expect(siteOf(`w-${WS}.data.loamz.com`)).toEqual({ kind: "workspace", ws: WS, base: "data.loamz.com" });
    // Anything that only looks like one is the account site, never a workspace.
    for (const h of ["w-nope.data.loamz.com", `x-${WS}.data.loamz.com`, `w-${WS}`, "data.loamz.com"]) {
      expect(siteOf(h).kind).toBe("account");
    }
  });

  const state = (origin: string) => `nonce.${btoa(origin).replace(/\+/g, "-").replace(/\//g, "_")}`;
  it("hands a sign-in code only to a workspace site of this account site", () => {
    const own = `http://w-${WS}.localhost:5180`;
    expect(relayTarget(state(own), "http:", "localhost:5180")).toBe(own);
  });
  it("refuses everywhere else", () => {
    const base = "data.loamz.com";
    for (const origin of [
      `https://w-${WS}.evil.com`, //                  another domain
      `https://w-${WS}.${base}.evil.com`, //          a lookalike
      `https://${base}`, //                           the account site itself
      `http://w-${WS}.${base}`, //                    the wrong protocol
      `https://w-${WS}.${base}/steal`, //             a path (not an origin)
      `https://user@w-${WS}.${base}`, //              credentials in the address
    ]) {
      expect(relayTarget(state(origin), "https:", base), origin).toBeNull();
    }
    for (const bad of ["", "nodot", "a.", "a.!!!", `a.${btoa("not a url")}`]) {
      expect(relayTarget(bad, "https:", base), bad).toBeNull();
    }
  });
});

describe("routes", () => {
  it("reads the account site's addresses", () => {
    expect(parseRoute("/", "account")).toEqual({ screen: "home" });
    expect(parseRoute("/account/acme/activity", "account")).toEqual({ screen: "account", org: "acme", tab: "activity" });
    expect(parseRoute("/account/acme", "account")).toEqual({ screen: "account", org: "acme", tab: "workspaces" });
    expect(parseRoute("/account/personal%3Aabc/admins", "account")).toEqual({ screen: "account", org: "personal:abc", tab: "admins" });
    expect(parseRoute("/account/acme/nonsense", "account")).toEqual({ screen: "account", org: "acme", tab: "workspaces" });
    expect(parseRoute("/catalog", "account")).toEqual({ screen: "home" });
  });
  it("reads a workspace site's addresses", () => {
    expect(parseRoute("/", "workspace", WS)).toEqual({ screen: "workspace", ws: WS });
    expect(parseRoute("/catalog", "workspace", WS)).toEqual({ screen: "catalog", ws: WS, id: null });
    expect(parseRoute(`/catalog/${id}`, "workspace", WS)).toEqual({ screen: "catalog", ws: WS, id });
    expect(parseRoute("/catalog/<script>", "workspace", WS)).toEqual({ screen: "catalog", ws: WS, id: null });
    expect(parseRoute("/jobs", "workspace", WS)).toEqual({ screen: "jobs", ws: WS });
    expect(parseRoute("/jobs/job-123", "workspace", WS)).toEqual({ screen: "job", ws: WS, id: "job-123" });
    expect(parseRoute("/settings", "workspace", WS)).toEqual({ screen: "settings", ws: WS, tab: "members" });
    expect(parseRoute("/settings/catalogs", "workspace", WS)).toEqual({ screen: "settings", ws: WS, tab: "members" }); // no such tab any more
    expect(parseRoute("/settings/nonsense", "workspace", WS)).toEqual({ screen: "settings", ws: WS, tab: "members" });
    expect(parseRoute("/sql", "workspace", WS)).toEqual({ screen: "sql", ws: WS });
    expect(parseRoute("/compute", "workspace", WS)).toEqual({ screen: "compute", ws: WS });
    expect(parseRoute("/account/acme/compute", "account")).toEqual({ screen: "account", org: "acme", tab: "workspaces" }); // compute is the workspace's now
    expect(parseRoute("/account/acme", "workspace", WS)).toEqual({ screen: "workspace", ws: WS }); // a workspace site has no account console
  });
  it("writes the address it reads", () => {
    for (const [r, kind] of [
      [{ screen: "home" }, "account"],
      [{ screen: "account", org: "personal:abc", tab: "erase" }, "account"],
      [{ screen: "workspace", ws: WS }, "workspace"],
      [{ screen: "catalog", ws: WS, id: null }, "workspace"],
      [{ screen: "catalog", ws: WS, id }, "workspace"],
      [{ screen: "settings", ws: WS, tab: "members" }, "workspace"],
      [{ screen: "settings", ws: WS, tab: "entitlements" }, "workspace"],
      [{ screen: "sql", ws: WS }, "workspace"],
      [{ screen: "jobs", ws: WS }, "workspace"],
      [{ screen: "job", ws: WS, id: "job-123" }, "workspace"],
      [{ screen: "compute", ws: WS }, "workspace"],
      [{ screen: "mlflow-experiment", ws: WS, id, tab: "runs" }, "workspace"],
      [{ screen: "mlflow-experiment", ws: WS, id, tab: "traces" }, "workspace"],
      [{ screen: "mlflow-experiment", ws: WS, id, tab: "traces", traceId: "tr-1" }, "workspace"],
      [{ screen: "mlflow-prompt", ws: WS, id }, "workspace"],
      [{ screen: "mlflow-model", ws: WS, id }, "workspace"],
      [{ screen: "account", org: "acme", tab: "people" }, "account"],
    ] as const) {
      expect(parseRoute(hrefOf(r), kind, WS)).toEqual(r);
    }
  });
  it("reads MLflow object and trace addresses", () => {
    expect(parseRoute(`/mlflow/experiments/${id}/traces/tr-1`, "workspace", WS)).toEqual({
      screen: "mlflow-experiment",
      ws: WS,
      id,
      tab: "traces",
      traceId: "tr-1",
    });
    expect(parseRoute(`/mlflow/prompts/${id}`, "workspace", WS)).toEqual({ screen: "mlflow-prompt", ws: WS, id });
    expect(parseRoute(`/mlflow/models/${id}`, "workspace", WS)).toEqual({ screen: "mlflow-model", ws: WS, id });
  });
});

describe("tokens", () => {
  const jwt = (claims: object) => `h.${btoa(JSON.stringify(claims)).replace(/=+$/, "")}.s`;
  it("reads the expiry", () => expect(expiryOf(jwt({ exp: 1700000000 }))).toBe(1700000000_000));
  it("treats anything unreadable as already expired", () => {
    expect(expiryOf("garbage")).toBe(0);
    expect(expiryOf(jwt({ sub: "x" }))).toBe(0);
    expect(expiryOf("")).toBe(0);
  });
});

describe("errors", () => {
  it("uses the server's own words", async () => {
    const e = await readError(new Response(JSON.stringify({ detail: "sales already exists here" }), { status: 409 }));
    expect([e.status, e.message]).toEqual([409, "sales already exists here"]);
  });
  it("never shows an internal message for a server fault", async () => {
    const e = await readError(new Response("<html>boom</html>", { status: 502 }));
    expect(e.message).toBe("Something went wrong on our side.");
  });
});

describe("names and kinds", () => {
  it("follows the server's rule for names", () => {
    for (const ok of ["sales", "sales_2026", "a"]) expect(validName(ok)).toBe(true);
    for (const bad of ["", "Sales", "1a", "a-b", "a b", "../x", "a".repeat(64)]) expect(validName(bad)).toBe(false);
  });
  it("offers only what can be made inside a thing", () => {
    expect(childKinds(null)).toEqual(["catalog"]);
    expect(childKinds("catalog")).toEqual(["schema"]);
    expect(childKinds("schema")).toEqual(["volume", "table", "view"]);
    expect(childKinds("volume")).toEqual([]);
  });
  it("shortens ids but leaves names alone", () => {
    expect(shortId(id)).toBe("c480ec64");
    expect(shortId("ana")).toBe("ana");
    expect(shortId("agent-helper")).toBe("agent-helper");
  });
});

describe("words", () => {
  it("sizes and times", () => {
    expect(bytes(0)).toBe("0 B");
    expect(bytes(1536)).toBe("1.5 KB");
    expect(bytes(48000)).toBe("47 KB");
    expect(when(1000, 1000 + 20_000)).toBe("just now");
    expect(when(0, 5 * 60_000)).toBe("5 min ago");
  });
  it("names a refusal by what it tried", () => {
    expect(say("write", "denied")).toBe("Tried to write to");
    expect(say("write", "ok")).toBe("write");
    expect(say("create.volume")).toBe("Created a volume");
    expect(say("grant.reader")).toBe("Gave reader access");
  });
  it("shows a name for a target when one is known", () => {
    expect(parseTarget(`volume ${id}/a/b.csv`)).toMatchObject({ kind: "volume", id, path: "/a/b.csv" });
    expect(shortTarget(`volume ${id}/a/b.csv`, { [id]: "uploads" })).toBe("volume uploads/a/b.csv");
    expect(shortTarget(`volume ${id}`)).toBe("volume c480ec64…");
    expect(shortTarget("tenant")).toBe("tenant");
  });
});

describe("results", () => {
  it("writes CSV a spreadsheet reads as data, never as a formula", () => {
    const cols = [{ name: "name" }, { name: "note" }];
    const csv = toCsv(cols, [["Ana", 'said "hi", twice'], ["=HYPERLINK(\"http://evil\")", "+1"], ["-2", "@SUM(A1)"], [42, null], ["line\nbreak", { a: 1 }]]);
    const rows = csv.split("\r\n");
    expect(rows[0]).toBe("name,note");
    expect(rows[1]).toBe('Ana,"said ""hi"", twice"');
    expect(rows[2]).toBe(`"'=HYPERLINK(""http://evil"")",'+1`);
    expect(rows[3]).toBe("'-2,'@SUM(A1)");
    expect(rows[4]).toBe("42,"); // a number is a number, and null is empty
    expect(csv).toContain('"{""a"":1}"');
  });
  it("shows cells as text", () => {
    expect([cellText(null), cellText(undefined), cellText(5), cellText(true), cellText([1, 2])]).toEqual(["", "", "5", "true", "[1,2]"]);
  });
  it("names a tab from the first words of its statement", () => {
    expect(titleOf("SELECT * FROM a.b.c", "Query 1")).toBe("SELECT * FROM a.b.c");
    expect(titleOf("-- note\nSELECT   count(*)\nFROM   shop.main.orders WHERE x", "Query 1")).toBe("SELECT count(*) FROM sho…");
    expect(titleOf("  \n ", "Query 1")).toBe("Query 1");
  });
});


describe("computeState", () => {
  const now = 1_000_000;
  it("keeps a serverless warehouse running for a minute after its last statement, then stopped", () => {
    const base = { kind: "serverless" as const, online: true, stopped_ms: 0, starting: false };
    expect(computeState({ ...base, last_used_ms: now - 5_000 }, now)).toBe("running");
    expect(computeState({ ...base, last_used_ms: now - IDLE_STOP_MS - 1 }, now)).toBe("stopped");
    expect(computeState({ ...base, last_used_ms: 0 }, now)).toBe("stopped");
    expect(computeState({ ...base, last_used_ms: 0, starting: true }, now)).toBe("starting");
    // Stopped by hand after its last use: stopped now, not a minute from now.
    expect(computeState({ ...base, last_used_ms: now - 5_000, stopped_ms: now - 1_000 }, now)).toBe("stopped");
    expect(computeState({ ...base, last_used_ms: now - 500, stopped_ms: now - 5_000 }, now)).toBe("running");
  });
  it("shows a machine as running only while its agent answers", () => {
    expect(computeState({ kind: "agent", online: true, last_used_ms: 0, stopped_ms: 0, starting: false }, now)).toBe("running");
    expect(computeState({ kind: "agent", online: false, last_used_ms: now, stopped_ms: 0, starting: false }, now)).toBe("offline");
  });
  it("words the size", () => {
    expect(sizeLabel({ max_cpu_millis: 1000, max_memory_mb: 2048 })).toBe("1 CPU · 2 GB");
    expect(sizeLabel({ max_cpu_millis: 4000, max_memory_mb: 1536 })).toBe("4 CPUs · 1.5 GB");
  });
});

describe("elapsedText", () => {
  it("words a wait in the unit it is long enough for", () => {
    expect(elapsedText(420)).toBe("420 ms");
    expect(elapsedText(10_432)).toBe("10.4 s");
    expect(elapsedText(125_000)).toBe("2 min 5 s");
  });
});

describe("kinds and privileges", () => {
  it("labels every kind distinctly", () => {
    expect(kindLabel.catalog).toBe("Catalog");
    expect(kindLabel.schema).toBe("Schema");
    expect(kindLabel.table).toBe("Table");
    expect(kindLabel.volume).toBe("Volume");
    expect(kindLabel.view).toBe("View");
    expect(kindLabel.experiment).toBe("Experiment");
    expect(kindLabel.model).toBe("Model");
    expect(kindLabel.prompt).toBe("Prompt");
    expect(kindLabel.function).toBe("Function");
  });

  it("provides an icon for every kind", () => {
    const kinds = [
      "catalog",
      "schema",
      "table",
      "volume",
      "view",
      "experiment",
      "model",
      "prompt",
      "function",
    ] as const;
    for (const k of kinds) {
      expect(kindIcon[k]).toBeDefined();
    }
  });

  it("groups schema children into categories including AI kinds and functions", () => {
    expect(GROUPS.map((g) => g.label)).toEqual([
      "Tables",
      "Volumes",
      "Experiments",
      "Models",
      "Prompts",
      "Functions",
    ]);
    expect(GROUPS.find((g) => g.label === "Tables")?.kinds).toEqual(["table", "view"]);
    expect(GROUPS.find((g) => g.label === "Volumes")?.kinds).toEqual(["volume"]);
    expect(GROUPS.find((g) => g.label === "Experiments")?.kinds).toEqual(["experiment"]);
    expect(GROUPS.find((g) => g.label === "Models")?.kinds).toEqual(["model"]);
    expect(GROUPS.find((g) => g.label === "Prompts")?.kinds).toEqual(["prompt"]);
    expect(GROUPS.find((g) => g.label === "Functions")?.kinds).toEqual(["function"]);
  });

  it("provides plain labels for privileges", () => {
    expect(getPrivilegeLabel("CREATE_EXPERIMENT")).toBe("Create experiment");
    expect(getPrivilegeLabel("CREATE_MODEL")).toBe("Create model");
    expect(getPrivilegeLabel("CREATE_PROMPT")).toBe("Create prompt");
    expect(getPrivilegeLabel("CREATE_FUNCTION")).toBe("Create function");
    expect(getPrivilegeLabel("SELECT")).toBe("Select");
    expect(getPrivilegeLabel("MODIFY")).toBe("Modify");
    expect(getPrivilegeLabel("READ_VOLUME")).toBe("Read volume");
    expect(getPrivilegeLabel("WRITE_VOLUME")).toBe("Write volume");
    expect(getPrivilegeLabel("EXECUTE")).toBe("Execute");
    expect(getPrivilegeLabel("MANAGE")).toBe("Manage");
    expect(getPrivilegeLabel("ALL_PRIVILEGES")).toBe("All privileges");
    // Fallback formatting for unknown privileges
    expect(getPrivilegeLabel("CUSTOM_ACTION")).toBe("Custom action");
  });
});

describe("cron in plain English", () => {
  it("translates every minute", () => {
    expect(cronToEnglish("* * * * *")).toBe("Every minute");
    expect(cronToEnglish("*/1 * * * *")).toBe("Every minute");
  });

  it("translates hourly expressions", () => {
    expect(cronToEnglish("0 * * * *")).toBe("Every hour");
    expect(cronToEnglish("@hourly")).toBe("Every hour");
    expect(cronToEnglish("15 * * * *")).toBe("Every hour at minute 15");
  });

  it("translates daily at HH:MM", () => {
    expect(cronToEnglish("0 0 * * *")).toBe("Every day at 00:00 UTC");
    expect(cronToEnglish("30 9 * * *")).toBe("Every day at 09:30 UTC");
    expect(cronToEnglish("15 14 * * *")).toBe("Every day at 14:15 UTC");
    expect(cronToEnglish("@daily")).toBe("Every day at 00:00 UTC");
    expect(cronToEnglish("@midnight")).toBe("Every day at 00:00 UTC");
  });

  it("translates weekday mornings and weekdays", () => {
    expect(cronToEnglish("0 9 * * 1-5")).toBe("Every weekday at 09:00 UTC");
    expect(cronToEnglish("0 0 9 * * 1-5 *")).toBe("Every weekday at 09:00 UTC");
    expect(cronToEnglish("0 8 * * MON-FRI")).toBe("Every weekday at 08:00 UTC");
    expect(cronToEnglish("30 7 * * 1-5")).toBe("Every weekday at 07:30 UTC");
  });

  it("translates monthly expressions", () => {
    expect(cronToEnglish("0 0 1 * *")).toBe("Every month on day 1 at 00:00 UTC");
    expect(cronToEnglish("30 9 15 * *")).toBe("Every month on day 15 at 09:30 UTC");
    expect(cronToEnglish("@monthly")).toBe("Every month on day 1 at 00:00 UTC");
  });

  it("translates every N hours and minutes", () => {
    expect(cronToEnglish("*/5 * * * *")).toBe("Every 5 minutes");
    expect(cronToEnglish("*/15 * * * *")).toBe("Every 15 minutes");
    expect(cronToEnglish("*/30 * * * *")).toBe("Every 30 minutes");
    expect(cronToEnglish("0 */2 * * *")).toBe("Every 2 hours UTC");
    expect(cronToEnglish("0 */6 * * *")).toBe("Every 6 hours UTC");
    expect(cronToEnglish("15 */2 * * *")).toBe("Every 2 hours at minute 15 UTC");
  });

  it("translates weekly expressions", () => {
    expect(cronToEnglish("0 0 * * 0")).toBe("Every week on Sunday at 00:00 UTC");
    expect(cronToEnglish("0 9 * * 1")).toBe("Every week on Monday at 09:00 UTC");
    expect(cronToEnglish("@weekly")).toBe("Every week on Sunday at 00:00 UTC");
  });

  it("translates fixed intervals in seconds", () => {
    expect(intervalToEnglish(60)).toBe("Every minute");
    expect(intervalToEnglish(300)).toBe("Every 5 minutes");
    expect(intervalToEnglish(3600)).toBe("Every hour");
    expect(intervalToEnglish(7200)).toBe("Every 2 hours");
    expect(intervalToEnglish(86400)).toBe("Every day");
    expect(intervalToEnglish("172800")).toBe("Every 2 days");
    expect(intervalToEnglish(45)).toBe("Every 45 seconds");
  });

  it("translates cadence with kind", () => {
    expect(cadenceToEnglish("cron", "0 9 * * 1-5")).toBe("Every weekday at 09:00 UTC");
    expect(cadenceToEnglish("interval", "3600")).toBe("Every hour");
  });

  it("formats trigger description with state", () => {
    expect(
      triggerDescription({
        state: "active",
        cadence_kind: "cron",
        cadence: "0 9 * * 1-5",
      })
    ).toEqual({
      status: "Scheduled",
      cadenceText: "Every weekday at 09:00 UTC",
      full: "Scheduled (Every weekday at 09:00 UTC)",
    });

    expect(
      triggerDescription({
        state: "paused",
        cadence_kind: "cron",
        cadence: "0 0 * * *",
      })
    ).toEqual({
      status: "Paused - Scheduled",
      cadenceText: "Every day at 00:00 UTC",
      full: "Paused - Scheduled (Every day at 00:00 UTC)",
    });
  });
});

describe("pagination for runs table", () => {
  const makeRuns = (count: number, baseMs = 1_700_000_000_000) =>
    Array.from({ length: count }, (_, i) => ({
      id: `run-${i + 1}`,
      created_ms: baseMs + i * 60_000,
      started_ms: baseMs + i * 60_000,
    }));

  it("handles empty items list", () => {
    const res = paginateRuns([]);
    expect(res).toEqual({
      items: [],
      page: 1,
      pageSize: 20,
      totalItems: 0,
      totalPages: 1,
      hasNext: false,
      hasPrev: false,
      startIndex: 0,
      endIndex: 0,
    });
  });

  it("paginates with default 20 per page", () => {
    const runs = makeRuns(45);
    const page1 = paginateRuns(runs, { page: 1 });
    expect(page1.items.length).toBe(20);
    expect(page1.page).toBe(1);
    expect(page1.pageSize).toBe(20);
    expect(page1.totalItems).toBe(45);
    expect(page1.totalPages).toBe(3);
    expect(page1.hasPrev).toBe(false);
    expect(page1.hasNext).toBe(true);
    expect(page1.items[0].id).toBe("run-1");
    expect(page1.items[19].id).toBe("run-20");

    const page2 = paginateRuns(runs, { page: 2 });
    expect(page2.items.length).toBe(20);
    expect(page2.page).toBe(2);
    expect(page2.hasPrev).toBe(true);
    expect(page2.hasNext).toBe(true);
    expect(page2.items[0].id).toBe("run-21");
    expect(page2.items[19].id).toBe("run-40");

    const page3 = paginateRuns(runs, { page: 3 });
    expect(page3.items.length).toBe(5);
    expect(page3.page).toBe(3);
    expect(page3.hasPrev).toBe(true);
    expect(page3.hasNext).toBe(false);
    expect(page3.items[0].id).toBe("run-41");
    expect(page3.items[4].id).toBe("run-45");
  });

  it("clamps out-of-bounds page numbers", () => {
    const runs = makeRuns(25);
    const below = paginateRuns(runs, { page: 0 });
    expect(below.page).toBe(1);

    const above = paginateRuns(runs, { page: 999 });
    expect(above.page).toBe(2);
  });

  it("filters runs with startedBefore", () => {
    const base = 1_700_000_000_000;
    const runs = makeRuns(30, base);
    // Cutoff after run-15 (base + 15 * 60_000)
    const cutoff = base + 15 * 60_000;
    const res = paginateRuns(runs, { startedBefore: cutoff, pageSize: 10 });
    expect(res.totalItems).toBe(15);
    expect(res.totalPages).toBe(2);
    expect(res.items.length).toBe(10);
    expect(res.items.every((r) => r.created_ms < cutoff)).toBe(true);
  });
});

describe("job runs and schedules", () => {
  const dummyRun = (overrides: Partial<import("./api").Run>): import("./api").Run => ({
    id: "run-1",
    kind: "job",
    state: "succeeded",
    title: "Job Run",
    requested_by: "user-1",
    on_behalf_of: "",
    target_id: "target-1",
    created_ms: 1000,
    started_ms: 1010,
    finished_ms: 2000,
    error: "",
    exit_code: 0,
    cancelling: false,
    queued_ms: 10,
    run_ms: 990,
    launched: "scheduler",
    schedule_id: "sched-1",
    ...overrides,
  });

  it("filters runs for a schedule by schedule_id", () => {
    const runs = [
      dummyRun({ id: "r1", schedule_id: "sched-1" }),
      dummyRun({ id: "r2", schedule_id: "sched-2" }),
      dummyRun({ id: "r3", schedule_id: "sched-1" }),
      dummyRun({ id: "r4", schedule_id: null }),
      dummyRun({ id: "r5", schedule_id: undefined }),
    ];

    const sched1Runs = runsForSchedule(runs, "sched-1");
    expect(sched1Runs.map((r) => r.id)).toEqual(["r1", "r3"]);

    const sched2Runs = runsForSchedule(runs, "sched-2");
    expect(sched2Runs.map((r) => r.id)).toEqual(["r2"]);

    const emptyRuns = runsForSchedule(runs, "sched-missing");
    expect(emptyRuns).toEqual([]);
  });

  it("extracts the last 5 runs from a schedule's runs", () => {
    const runs = [
      dummyRun({ id: "r1", schedule_id: "sched-1" }),
      dummyRun({ id: "r2", schedule_id: "sched-1" }),
      dummyRun({ id: "r3", schedule_id: "sched-1" }),
      dummyRun({ id: "r4", schedule_id: "sched-1" }),
      dummyRun({ id: "r5", schedule_id: "sched-1" }),
      dummyRun({ id: "r6", schedule_id: "sched-1" }),
      dummyRun({ id: "r7", schedule_id: "sched-1" }),
    ];

    const last5 = last5Runs(runs);
    expect(last5.length).toBe(5);
    expect(last5.map((r) => r.id)).toEqual(["r1", "r2", "r3", "r4", "r5"]);

    const shortList = [dummyRun({ id: "r1" }), dummyRun({ id: "r2" })];
    expect(last5Runs(shortList).length).toBe(2);
    expect(last5Runs([]).length).toBe(0);
  });

  it("maps launched field correctly", () => {
    const scheduled = dummyRun({ launched: "scheduler" });
    const manual = dummyRun({ launched: "manual" });

    expect(scheduled.launched).toBe("scheduler");
    expect(manual.launched).toBe("manual");
  });

  it("detects and parses server-written import jobs", () => {
    const humanScript = "import duckdb\nprint('hello world')\n";
    expect(isImportJob(humanScript)).toBe(false);

    const spec = {
      target: "main.default.customers",
      format: "csv",
      mode: "create",
      workspace: "ws-1",
      source: { path: "raw/customers.csv" },
    };
    const hex = Buffer.from(JSON.stringify(spec)).toString("hex");
    const serverScript = `# Brings one file in as an Iceberg table. Written by the server\nimport json\nSPEC = json.loads(bytes.fromhex("${hex}").decode())\n`;

    expect(isImportJob(serverScript)).toBe(true);

    const stdout = '{"rows": 1250, "table": "main.default.customers"}\n';
    const parsed = parseImportJob(serverScript, stdout);

    expect(parsed.target).toBe("main.default.customers");
    expect(parsed.source).toBe("raw/customers.csv");
    expect(parsed.format).toBe("csv");
    expect(parsed.mode).toBe("create");
    expect(parsed.rows).toBe(1250);
  });

  it("parses import job from remote url source", () => {
    const spec = {
      target: "main.default.remote_table",
      format: "parquet",
      mode: "replace",
      workspace: "ws-1",
      source: { fetched: true },
    };
    const hex = Buffer.from(JSON.stringify(spec)).toString("hex");
    const serverScript = `# Brings one file in as an Iceberg table.\nSPEC = json.loads(bytes.fromhex("${hex}").decode())`;

    const parsed = parseImportJob(serverScript, '{"rows": 500, "table": "main.default.remote_table"}');
    expect(parsed.target).toBe("main.default.remote_table");
    expect(parsed.source).toBe("Web address");
    expect(parsed.format).toBe("parquet");
    expect(parsed.mode).toBe("replace");
    expect(parsed.rows).toBe(500);
  });
});

describe("Console Shell: ListPattern & GlobalSearch utilities", () => {
  interface MockItem {
    id: string;
    name: string;
    owner: string;
    type?: string;
    created_ms: number;
    extra?: string;
  }

  const sampleItems: MockItem[] = [
    { id: "1", name: "Alpha", owner: "user:ana", type: "table", created_ms: 1000, extra: "dataset" },
    { id: "2", name: "Beta", owner: "user:bob", type: "volume", created_ms: 2000, extra: "storage" },
    { id: "3", name: "Gamma", owner: "user:ana", type: "table", created_ms: 3000, extra: "report" },
    { id: "4", name: "Delta", owner: "sp:pipeline", type: "query", created_ms: 4000, extra: "daily" },
  ];

  it("filters items by name and extra text search", () => {
    const res = filterItems(sampleItems, {
      searchQuery: "gam",
      getName: (i) => i.name,
      getSearchableText: (i) => i.extra ?? "",
    });
    expect(res.map((r) => r.name)).toEqual(["Gamma"]);

    const extraMatch = filterItems(sampleItems, {
      searchQuery: "storage",
      getName: (i) => i.name,
      getSearchableText: (i) => i.extra ?? "",
    });
    expect(extraMatch.map((r) => r.name)).toEqual(["Beta"]);
  });

  it("filters items by owner ('all', 'mine', and specific)", () => {
    const mine = filterItems(sampleItems, {
      ownerFilter: "mine",
      mySubject: "ana",
      getOwner: (i) => i.owner,
    });
    expect(mine.map((r) => r.name)).toEqual(["Alpha", "Gamma"]);

    const specific = filterItems(sampleItems, {
      ownerFilter: "sp:pipeline",
      getOwner: (i) => i.owner,
    });
    expect(specific.map((r) => r.name)).toEqual(["Delta"]);
  });

  it("filters items by type", () => {
    const tables = filterItems(sampleItems, {
      typeFilter: "table",
      getType: (i) => i.type,
    });
    expect(tables.map((r) => r.name)).toEqual(["Alpha", "Gamma"]);
  });

  it("sorts items by string and numeric fields ascending and descending", () => {
    const ascName = sortItems(sampleItems, (i) => i.name, "asc");
    expect(ascName.map((i) => i.name)).toEqual(["Alpha", "Beta", "Delta", "Gamma"]);

    const descName = sortItems(sampleItems, (i) => i.name, "desc");
    expect(descName.map((i) => i.name)).toEqual(["Gamma", "Delta", "Beta", "Alpha"]);

    const ascTime = sortItems(sampleItems, (i) => i.created_ms, "asc");
    expect(ascTime.map((i) => i.name)).toEqual(["Alpha", "Beta", "Gamma", "Delta"]);

    const descTime = sortItems(sampleItems, (i) => i.created_ms, "desc");
    expect(descTime.map((i) => i.name)).toEqual(["Delta", "Gamma", "Beta", "Alpha"]);
  });

  it("paginates items into 50-item pages", () => {
    const many = Array.from({ length: 125 }, (_, idx) => ({
      id: String(idx),
      name: `Item ${idx}`,
      owner: "user:ana",
      created_ms: idx,
    }));

    const page0 = paginateItems(many, 0, 50);
    expect(page0.items.length).toBe(50);
    expect(page0.startItem).toBe(1);
    expect(page0.endItem).toBe(50);
    expect(page0.totalPages).toBe(3);

    const page1 = paginateItems(many, 1, 50);
    expect(page1.items.length).toBe(50);
    expect(page1.startItem).toBe(51);
    expect(page1.endItem).toBe(100);

    const page2 = paginateItems(many, 2, 50);
    expect(page2.items.length).toBe(25);
    expect(page2.startItem).toBe(101);
    expect(page2.endItem).toBe(125);
  });

  it("groups search results across catalogs, queries, and schedules with kind precedence", () => {
    const catalogHits = [
      { id: "h1", kind: "table" as const, parent_id: "s1", name: "trips", description: null, tags: [], owner: "ana", classification: "", placement: "", consistency: "", created_ms: 1, path: "nyc.main.trips" },
      { id: "h2", kind: "experiment" as const, parent_id: "s1", name: "churn_exp", description: null, tags: [], owner: "ana", classification: "", placement: "", consistency: "", created_ms: 1, path: "nyc.main.churn_exp" },
    ];
    const queries = [
      { id: "q1", owner: "ana", name: "Recent bookings", sql: "SELECT * FROM trips", target_id: "", created_ms: 1, updated_ms: 2 },
    ];
    const schedules = [
      { id: "s1", name: "Nightly ETL", state: "active" as const, cadence_kind: "cron" as const, cadence: "0 0 * * *", next_run_ms: 0, alerts_enabled: false, last_error: "", owner: "ana", created_ms: 1 },
    ];

    const groups = groupSearchResults(catalogHits, queries, schedules);
    expect(groups.map((g) => g.groupTitle)).toEqual([
      "Tables",
      "Saved Queries",
      "Jobs & Pipelines",
      "Experiments",
    ]);

    const flat = flattenSearchGroups(groups);
    expect(flat.length).toBe(4);
    expect(flat[0]?.title).toBe("trips");
    expect(flat[1]?.title).toBe("Recent bookings");
    expect(flat[2]?.title).toBe("Nightly ETL");
    expect(flat[3]?.title).toBe("churn_exp");
  });
});

describe("workspace tree and file path utilities", () => {
  it("joins paths safely with proper slash handling", () => {
    expect(joinPath("", "file.py")).toBe("file.py");
    expect(joinPath("folder", "file.py")).toBe("folder/file.py");
    expect(joinPath("/folder/", "/file.py")).toBe("folder/file.py");
    expect(joinPath("a/b", "c/d")).toBe("a/b/c/d");
    expect(joinPath("folder", "")).toBe("folder");
  });

  it("determines parent directory paths correctly", () => {
    expect(parentPath("file.py")).toBe("");
    expect(parentPath("folder/file.py")).toBe("folder");
    expect(parentPath("a/b/c/file.py")).toBe("a/b/c");
    expect(parentPath("/a/b/file.py/")).toBe("a/b");
  });

  it("identifies code files and detects languages", () => {
    expect(isCodeFile("script.py")).toBe(true);
    expect(isCodeFile("query.sql")).toBe(true);
    expect(isCodeFile("QUERY.SQL")).toBe(true);
    expect(isCodeFile("data.csv")).toBe(false);
    expect(isCodeFile("readme.md")).toBe(false);

    expect(fileLanguage("pipeline.py")).toBe("python");
    expect(fileLanguage("transform.sql")).toBe("sql");
    expect(fileLanguage("notes.txt")).toBe("text");
    expect(fileLanguage("config.json")).toBe("text");
  });

  it("builds hierarchical file trees from flat lists", () => {
    const flatFiles = [
      { path: "src/etl/extract.py", size: 1024, modified_ms: 1 },
      { path: "src/etl/transform.sql", size: 512, modified_ms: 2 },
      { path: "src/main.py", size: 256, modified_ms: 3 },
      { path: "README.md", size: 128, modified_ms: 4 },
    ];

    const tree = buildFileTree(flatFiles);
    // Top-level should have 1 folder ("src") and 1 file ("README.md"), sorted dirs first
    expect(tree.length).toBe(2);
    expect(tree[0]?.name).toBe("src");
    expect(tree[0]?.isDir).toBe(true);
    expect(tree[1]?.name).toBe("README.md");
    expect(tree[1]?.isDir).toBe(false);

    // Inside "src": folder "etl" and file "main.py"
    const srcChildren = tree[0]?.children ?? [];
    expect(srcChildren.length).toBe(2);
    expect(srcChildren[0]?.name).toBe("etl");
    expect(srcChildren[0]?.isDir).toBe(true);
    expect(srcChildren[1]?.name).toBe("main.py");
    expect(srcChildren[1]?.isDir).toBe(false);

    // Inside "etl": extract.py and transform.sql
    const etlChildren = srcChildren[0]?.children ?? [];
    expect(etlChildren.length).toBe(2);
    expect(etlChildren[0]?.name).toBe("extract.py");
    expect(etlChildren[1]?.name).toBe("transform.sql");
  });

  it("respects openFolders sets in buildFileTree", () => {
    const flatFiles = [
      { path: "folder1/file1.py", size: 100, modified_ms: 1 },
      { path: "folder2/file2.py", size: 200, modified_ms: 2 },
    ];

    // Only folder1 is open
    const openSet = new Set(["folder1"]);
    const tree = buildFileTree(flatFiles, openSet);

    const f1 = tree.find((n) => n.name === "folder1");
    const f2 = tree.find((n) => n.name === "folder2");

    expect(f1?.children).toBeDefined();
    expect(f1?.children?.length).toBe(1);
    expect(f2?.children).toBeUndefined();
  });
});

describe("dirty state tracking", () => {
  const isDirty = (value: string, savedValue?: string): boolean => {
    return savedValue !== undefined ? value !== savedValue : false;
  };

  it("marks as clean when value matches savedValue", () => {
    expect(isDirty("print('hi')", "print('hi')")).toBe(false);
  });

  it("marks as dirty when value differs from savedValue", () => {
    expect(isDirty("print('hi 2')", "print('hi')")).toBe(true);
  });

  it("treats undefined savedValue as clean (uninitialized / newly loaded)", () => {
    expect(isDirty("print('hello')", undefined)).toBe(false);
  });

  it("clears dirty state once saved", () => {
    let saved = "select 1;";
    let current = "select 2;";
    expect(isDirty(current, saved)).toBe(true);

    // Simulate save
    saved = current;
    expect(isDirty(current, saved)).toBe(false);
  });
});

describe("ingest wizard utilities", () => {
  it("parses 3-level target table names strictly", () => {
    expect(parseTargetTable("nyc.main.trips")).toEqual({
      catalog: "nyc",
      schema: "main",
      table: "trips",
    });
    expect(parseTargetTable("dev.analytics.daily_users")).toEqual({
      catalog: "dev",
      schema: "analytics",
      table: "daily_users",
    });
    expect(parseTargetTable("trips")).toBeNull();
    expect(parseTargetTable("main.trips")).toBeNull();
    expect(parseTargetTable("a.b.c.d")).toBeNull();
    expect(parseTargetTable("nyc.main.invalid-table")).toBeNull();
    expect(parseTargetTable("")).toBeNull();
  });

  it("infers file formats correctly", () => {
    expect(inferFormat("data.parquet")).toBe("parquet");
    expect(inferFormat("s3://bucket/path/file.PARQUET?token=xyz")).toBe("parquet");
    expect(inferFormat("data.csv")).toBe("csv");
    expect(inferFormat("https://example.com/data.csv#heading")).toBe("csv");
    expect(inferFormat("unknown_file")).toBe("csv");
  });

  it("validates ingest requests correctly", () => {
    // Valid on-demand volume ingest
    expect(
      validateIngestRequest({
        sourceType: "volume",
        volume: "vol-1",
        folder: "incoming",
        target: "nyc.main.trips",
        mode: "append",
      })
    ).toEqual({ valid: true });

    // Valid on-demand URL ingest
    expect(
      validateIngestRequest({
        sourceType: "url",
        url: "https://example.com/trips.csv",
        target: "nyc.main.trips",
        mode: "create",
      })
    ).toEqual({ valid: true });

    // Invalid target
    expect(
      validateIngestRequest({
        sourceType: "volume",
        volume: "vol-1",
        folder: "incoming",
        target: "trips",
      }).valid
    ).toBe(false);

    // Invalid URL (not https)
    expect(
      validateIngestRequest({
        sourceType: "url",
        url: "http://example.com/trips.csv",
        target: "nyc.main.trips",
      }).valid
    ).toBe(false);

    // Scheduled URL ingest should fail (scheduled ingest only supported on volume folders)
    expect(
      validateIngestRequest({
        sourceType: "url",
        url: "https://example.com/trips.csv",
        target: "nyc.main.trips",
        executionOption: "schedule",
      }).valid
    ).toBe(false);

    // Valid scheduled volume ingest
    expect(
      validateIngestRequest({
        sourceType: "volume",
        volume: "vol-1",
        folder: "incoming",
        target: "nyc.main.trips",
        executionOption: "schedule",
        scheduleName: "nightly-trips-ingest",
        cadence: "0 2 * * *",
        maxFiles: 5,
      })
    ).toEqual({ valid: true });
  });

  it("formats ingest schedule definitions", () => {
    const rawSchedule = {
      id: "sched-1",
      name: "ETL Ingest",
      definition: {
        kind: "ingest",
        ingest: {
          volume: "vol-abc",
          folder: "raw/orders",
          format: "parquet",
          target: "prod.sales.orders",
          max_files: 5,
        },
      },
    };

    const formatted = formatIngestSchedule(rawSchedule.definition);
    expect(formatted).toEqual({
      folder: "raw/orders",
      target: "prod.sales.orders",
      format: "parquet",
    });

    // Non-ingest definition returns null
    expect(formatIngestSchedule({ kind: "sql", sql: "SELECT 1" })).toBeNull();
  });

  it("derives clean default table names from file paths or URLs", () => {
    expect(deriveDefaultTableName("data/incoming/yellow_trips_2024.csv")).toBe("yellow_trips_2024");
    expect(deriveDefaultTableName("https://example.com/files/daily-orders.parquet")).toBe("daily_orders");
    expect(deriveDefaultTableName("123_invalid_lead.csv")).toBe("invalid_lead");
  });
});

import { failureHeadline } from "./components/RunBits";

describe("failureHeadline", () => {
  it("picks the last exception and what follows it", () => {
    const err = 'Traceback (most recent call last):\n  File "x.py", line 2\n    boom()\n_duckdb.CatalogException: Catalog Error: Table missing does not exist!\nDid you mean "pg_tables"?\n';
    expect(failureHeadline(err)).toBe('_duckdb.CatalogException: Catalog Error: Table missing does not exist!\nDid you mean "pg_tables"?');
  });
  it("says nothing when there is no exception line", () => {
    expect(failureHeadline("killed\n")).toBeNull();
  });
});

describe("until", () => {
  const now = 1_000_000_000_000;
  it("says a time to come in words, and when() hands future times to it", () => {
    expect(until(now + 20_000, now)).toBe("in a moment");
    expect(until(now + 10 * 60_000, now)).toBe("in 10 min");
    expect(until(now + 9 * 3_600_000, now)).toBe("in 9 h");
    expect(when(now + 9 * 3_600_000, now)).toBe("in 9 h");
  });
});

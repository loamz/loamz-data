import { describe, expect, it, vi } from "vitest";
import { CatalogCache, type CatalogSource } from "../src/catalogCache";
import type { Securable } from "../src/model";
import { formatRunOutput, quoteName, span, type Run } from "../src/model";
import { resultsHtml } from "../src/resultsHtml";
import { parseSqlNotebook, serializeSqlNotebook, stripMagic } from "../src/sqlnb";
import { statements } from "../src/sqlContext";

const s = (id: string, kind: Securable["kind"], name: string, parent: string): Securable => ({ id, kind, name, parent_id: parent });

const tree: Record<string, Securable[]> = {
  "": [s("c1", "catalog", "nyc", ""), s("c2", "catalog", "Sales", "")],
  c1: [s("s1", "schema", "main", "c1")],
  s1: [s("t1", "table", "trips", "s1"), s("t2", "table", "zones", "s1"), s("v1", "view", "busy", "s1"), s("vol", "volume", "uploads", "s1")],
};

function source(): CatalogSource & { list: ReturnType<typeof vi.fn>; columns: ReturnType<typeof vi.fn>; clock: { t: number } } {
  const clock = { t: 0 };
  return {
    clock,
    list: vi.fn(async (p: string) => tree[p] ?? []),
    columns: vi.fn(async (id: string) => (id === "t1" ? [{ name: "trip_id", type: "long" }, { name: "Fare", type: "double" }] : [{ name: "zone_id", type: "long" }])),
    now: () => clock.t,
  };
}

describe("CatalogCache", () => {
  it("lists catalogs, schemas and tables without volumes, matching names without case", async () => {
    const c = new CatalogCache(source());
    expect((await c.catalogs()).map((n) => n.name)).toEqual(["nyc", "Sales"]);
    expect((await c.schemas("NYC")).map((n) => n.name)).toEqual(["main"]);
    expect((await c.tables("nyc", "MAIN")).map((n) => `${n.kind}:${n.name}`)).toEqual(["table:trips", "table:zones", "view:busy"]);
    expect(await c.tables("nope", "main")).toEqual([]);
  });

  it("asks once for the same thing within its life, again after it", async () => {
    const src = source();
    const c = new CatalogCache(src, 1000);
    await c.schemas("nyc");
    await c.schemas("nyc");
    expect(src.list).toHaveBeenCalledTimes(2); // "" and c1
    src.clock.t = 5000;
    await c.schemas("nyc");
    expect(src.list).toHaveBeenCalledTimes(4);
  });

  it("does not remember a failure", async () => {
    const src = source();
    src.list.mockRejectedValueOnce(new Error("down"));
    const c = new CatalogCache(src);
    await expect(c.catalogs()).rejects.toThrow("down");
    expect((await c.catalogs()).length).toBe(2);
  });

  it("gives the columns of a table with their types", async () => {
    const c = new CatalogCache(source());
    expect(await c.columns(["nyc", "main", "trips"])).toEqual([
      { name: "trip_id", kind: "column", detail: "long" },
      { name: "Fare", kind: "column", detail: "double" },
    ]);
    expect(await c.columns(["nyc", "main", "busy"])).toEqual([]);
    expect(await c.columns(["nyc", "main"])).toEqual([]);
  });

  it("answers a completion context, filtered by the prefix", async () => {
    const c = new CatalogCache(source());
    expect((await c.namesFor({ kind: "catalog", qualifier: [], prefix: "n", tables: [] })).map((n) => n.name)).toEqual(["nyc"]);
    expect((await c.namesFor({ kind: "table", qualifier: ["nyc", "main"], prefix: "tr", tables: [] })).map((n) => n.name)).toEqual(["trips"]);
    const cols = await c.namesFor({ kind: "column", qualifier: [], prefix: "f", tables: [["nyc", "main", "trips"], ["nyc", "main", "zones"]] });
    expect(cols.map((n) => n.name)).toEqual(["Fare"]);
    const all = await c.namesFor({ kind: "column", qualifier: [], prefix: "", tables: [["nyc", "main", "trips"], ["nyc", "main", "zones"]] });
    expect(all.map((n) => n.name)).toEqual(["trip_id", "Fare", "zone_id"]);
  });
});

describe("quoteName", () => {
  it("leaves plain names and quotes the rest", () => {
    expect(quoteName(["nyc", "main", "trips"])).toBe("nyc.main.trips");
    expect(quoteName(["nyc", "my schema", 'we"ird'])).toBe('nyc."my schema"."we""ird"');
    expect(quoteName(["1abc"])).toBe('"1abc"');
  });
});

describe("statements", () => {
  it("splits a notebook cell at semicolons outside strings and comments", () => {
    const all = statements("select 1;\n-- two;\nselect ';' ;\n\n");
    expect(all.map((x) => x.text)).toEqual(["select 1", "-- two;\nselect ';'"]);
  });
});

describe("the .sqlnb file", () => {
  it("round trips cells and the compute", () => {
    const nb = { compute: "c1", cells: [{ kind: "markdown" as const, source: "# hi" }, { kind: "code" as const, source: "select 1" }] };
    expect(parseSqlNotebook(serializeSqlNotebook(nb))).toEqual(nb);
  });
  it("an empty or damaged file is one empty SQL cell", () => {
    expect(parseSqlNotebook("")).toEqual({ cells: [{ kind: "code", source: "" }] });
    expect(parseSqlNotebook("{oops")).toEqual({ cells: [{ kind: "code", source: "" }] });
    expect(parseSqlNotebook('{"cells": [{"kind": "x", "source": 5}, 7]}').cells).toEqual([{ kind: "code", source: "" }]);
  });
  it("drops a %sql line from a cell", () => {
    expect(stripMagic("%sql select 1")).toBe("select 1");
    expect(stripMagic("%%sql\nselect 1")).toBe("\nselect 1");
    expect(stripMagic("select '%sql'")).toBe("select '%sql'");
  });
});

describe("run output text", () => {
  const base: Run = { id: "r1", kind: "job", state: "failed", title: "broken.py", created_ms: 0, run_ms: 800, error: "the program exited with 1", stderr: "Traceback\nValueError: boom\n" };
  it("says how it went, why it failed and what it printed", () => {
    const t = formatRunOutput({ ...base, stdout: "hello\n" });
    expect(t).toContain("broken.py");
    expect(t).toContain("State: Failed · ran 800 ms");
    expect(t).toContain("Why it failed\nthe program exited with 1");
    expect(t).toContain("Output\nhello");
    expect(t).toContain("Errors\nTraceback\nValueError: boom");
  });
  it("shows a result as tab-separated rows", () => {
    const t = formatRunOutput({ ...base, state: "succeeded", error: "", stderr: "", result: { columns: [{ name: "n", type: "long" }], rows: [[1], [2]], truncated: true } });
    expect(t).toContain("Result: 2 rows (stopped at the row limit)\nn\n1\n2");
    expect(t).not.toContain("Why it failed");
  });
  it("durations", () => {
    expect(span(450)).toBe("450 ms");
    expect(span(1500)).toBe("1.5 s");
    expect(span(125_000)).toBe("2 min 5 s");
  });
});

describe("results page", () => {
  it("only runs a script with its own nonce and shows values as text", () => {
    const html = resultsHtml("N0NCE", "vscode-resource:");
    expect(html).toContain("script-src 'nonce-N0NCE'");
    expect(html).toContain("default-src 'none'");
    expect(html).toContain('<script nonce="N0NCE">');
    expect(html).not.toContain("innerHTML");
    expect(html).toContain("textContent");
  });
});

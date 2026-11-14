import { describe, expect, it } from "vitest";
import { contextAt, scan, statementAt, tableRefs } from "../src/sqlContext";

/** The cursor is where the `|` is. */
function at(sql: string) {
  const offset = sql.indexOf("|");
  const text = sql.replace("|", "");
  return { text, offset };
}
const ctx = (sql: string) => {
  const { text, offset } = at(sql);
  return contextAt(text, offset);
};

describe("scan", () => {
  it("blanks strings, comments and quoted names but keeps offsets", () => {
    const s = scan("select 'a;b' -- x;\n, \"my;col\" /* y; */ from t");
    expect(s.masked).toHaveLength("select 'a;b' -- x;\n, \"my;col\" /* y; */ from t".length);
    expect(s.masked).not.toContain(";");
    expect(s.masked).toContain("from t");
    expect(s.inside).toBeNull();
  });
  it("says when the text ends inside something", () => {
    expect(scan("select 'abc").inside).toBe("string");
    expect(scan("select 1 -- note").inside).toBe("comment");
    expect(scan("select /* abc").inside).toBe("comment");
    expect(scan('select "abc').inside).toBe("identifier");
    expect(scan("select 'it''s'").inside).toBeNull();
  });
});

describe("statementAt", () => {
  const sql = "select 1;\nselect * from nyc.main.trips\nwhere fare > 5;\n-- done\n";
  it("finds the statement the cursor is in", () => {
    expect(statementAt(sql, 3)?.text).toBe("select 1");
    expect(statementAt(sql, sql.indexOf("where"))?.text).toBe("select * from nyc.main.trips\nwhere fare > 5");
  });
  it("takes the statement before when the cursor is after the last semicolon or on a comment", () => {
    expect(statementAt(sql, sql.length)?.text).toContain("where fare > 5");
  });
  it("is not fooled by a semicolon in a string or a comment", () => {
    expect(statementAt("select 'a;b' as x -- c;\n from t", 5)?.text).toBe("select 'a;b' as x -- c;\n from t");
  });
  it("finds nothing in a text with only comments", () => {
    expect(statementAt("-- nothing\n/* here */", 4)).toBeUndefined();
  });
  it("reports where the statement starts and ends", () => {
    const s = statementAt("  select 1  ;", 4);
    expect(s).toMatchObject({ text: "select 1", start: 2, end: 10 });
  });
});

describe("tableRefs", () => {
  it("finds tables and aliases", () => {
    expect(tableRefs("select * from nyc.main.trips t join nyc.main.zones as z on z.id = t.zone")).toEqual([
      { name: ["nyc", "main", "zones"], alias: "z" },
      { name: ["nyc", "main", "trips"], alias: "t" },
    ]);
  });
  it("does not take a keyword for an alias", () => {
    expect(tableRefs("select * from nyc.main.trips where fare > 1")).toEqual([{ name: ["nyc", "main", "trips"] }]);
    expect(tableRefs("select * from nyc.main.trips left join nyc.main.zones on 1=1")).toEqual([{ name: ["nyc", "main", "zones"] }, { name: ["nyc", "main", "trips"] }]);
  });
  it("finds tables in a comma list", () => {
    expect(tableRefs("select * from nyc.main.a x, nyc.main.b y where 1=1").map((r) => r.alias)).toEqual(["x", "y"]);
  });
  it("ignores names in strings and comments", () => {
    expect(tableRefs("select 'from nyc.main.x' -- from nyc.main.y\n from nyc.main.z")).toEqual([{ name: ["nyc", "main", "z"] }]);
  });
});

describe("contextAt: what is being typed", () => {
  it("a catalog after from or join", () => {
    expect(ctx("select * from ny|")).toMatchObject({ kind: "catalog", prefix: "ny", qualifier: [] });
    expect(ctx("select * from nyc.main.trips t join |")).toMatchObject({ kind: "catalog", prefix: "" });
    expect(ctx("insert into |")).toMatchObject({ kind: "catalog" });
  });

  it("a schema after one part, a table after two, a column after three", () => {
    expect(ctx("select * from nyc.|")).toMatchObject({ kind: "schema", qualifier: ["nyc"], prefix: "" });
    expect(ctx("select * from nyc.ma|")).toMatchObject({ kind: "schema", qualifier: ["nyc"], prefix: "ma" });
    expect(ctx("select * from nyc.main.|")).toMatchObject({ kind: "table", qualifier: ["nyc", "main"] });
    expect(ctx("select * from nyc.main.tr|")).toMatchObject({ kind: "table", prefix: "tr" });
    expect(ctx("select nyc.main.trips.fa| from nyc.main.trips")).toMatchObject({ kind: "column", tables: [["nyc", "main", "trips"]], prefix: "fa" });
  });

  it("columns of the tables in the statement, even when from comes after the cursor", () => {
    const c = ctx("select fa| from nyc.main.trips t join nyc.main.zones z on 1=1");
    expect(c).toMatchObject({ kind: "column", prefix: "fa" });
    expect(c?.tables).toEqual([
      ["nyc", "main", "zones"],
      ["nyc", "main", "trips"],
    ]);
    expect(ctx("select * from nyc.main.trips where di|")).toMatchObject({ kind: "column", tables: [["nyc", "main", "trips"]] });
    expect(ctx("select * from nyc.main.trips group by |")).toMatchObject({ kind: "column" });
  });

  it("a column of one table by its alias or its own name", () => {
    expect(ctx("select t.| from nyc.main.trips t")).toMatchObject({ kind: "column", tables: [["nyc", "main", "trips"]], prefix: "" });
    expect(ctx("select trips.fa| from nyc.main.trips")).toMatchObject({ kind: "column", tables: [["nyc", "main", "trips"]], prefix: "fa" });
  });

  it("only looks at the statement the cursor is in", () => {
    const c = ctx("select * from nyc.main.old;\nselect fa| from nyc.main.trips");
    expect(c?.tables).toEqual([["nyc", "main", "trips"]]);
  });

  it("nothing inside a string, a comment, a quoted name or a number", () => {
    expect(ctx("select 'nyc.|'")).toBeUndefined();
    expect(ctx("select 1 -- from nyc.|")).toBeUndefined();
    expect(ctx('select "my col|')).toBeUndefined();
    expect(ctx("select 12ab|")).toBeUndefined();
  });

  it("nothing after four dotted parts", () => {
    expect(ctx("select a.b.c.d.|")).toBeUndefined();
  });
});

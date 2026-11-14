// Reading SQL text just well enough to help: which statement the cursor is in, which tables a statement names, and what kind of name is being
// typed (a catalog, a schema, a table or a column). Not a parser: strings, comments and quoted names are blanked out, and the rest is matched with
// small patterns. Pure, so it is tested on its own.

export interface Scanned {
  /** The text with strings, comments and quoted names replaced by spaces (line breaks kept), so offsets still line up. */
  masked: string;
  /** Set when the text ends inside a string, a comment or a quoted name. */
  inside: "string" | "comment" | "identifier" | null;
}

const blank = (s: string): string => s.replace(/[^\n]/g, " ");

export function scan(text: string): Scanned {
  const out: string[] = [];
  let inside: Scanned["inside"] = null;
  let i = 0;
  while (i < text.length) {
    const c = text[i];
    const n = text[i + 1];
    if (c === "-" && n === "-") {
      const end = text.indexOf("\n", i);
      const stop = end === -1 ? text.length : end;
      if (end === -1) inside = "comment";
      out.push(blank(text.slice(i, stop)));
      i = stop;
    } else if (c === "/" && n === "*") {
      const end = text.indexOf("*/", i + 2);
      const stop = end === -1 ? text.length : end + 2;
      if (end === -1) inside = "comment";
      out.push(blank(text.slice(i, stop)));
      i = stop;
    } else if (c === "'" || c === '"') {
      let j = i + 1;
      while (j < text.length) {
        if (text[j] === c) {
          if (text[j + 1] === c) {
            j += 2;
            continue;
          }
          break;
        }
        j++;
      }
      const closed = j < text.length;
      if (!closed) inside = c === "'" ? "string" : "identifier";
      const stop = closed ? j + 1 : text.length;
      out.push(blank(text.slice(i, stop)));
      i = stop;
    } else {
      out.push(c ?? "");
      i++;
    }
  }
  return { masked: out.join(""), inside };
}

export interface StatementAt {
  /** The statement's text, trimmed. */
  text: string;
  start: number;
  end: number;
}

interface Span extends StatementAt {
  /** Where its stretch of the text begins and ends (between semicolons), blanks included. */
  from: number;
  to: number;
}

/** Every statement of a text: they end at `;` outside strings and comments, and a stretch with only blanks or comments is not one. */
export function statements(text: string): StatementAt[] {
  return spans(text).map(({ text: t, start, end }) => ({ text: t, start, end }));
}

function spans(text: string): Span[] {
  const { masked } = scan(text);
  const out: Span[] = [];
  let from = 0;
  for (let i = 0; i <= masked.length; i++) {
    if (i === masked.length || masked[i] === ";") {
      const raw = text.slice(from, i);
      if (masked.slice(from, i).trim() !== "") {
        const lead = raw.length - raw.trimStart().length;
        const body = raw.trim();
        out.push({ text: body, start: from + lead, end: from + lead + body.length, from, to: i });
      }
      from = i + 1;
    }
  }
  return out;
}

/** The statement the cursor is in. A cursor between statements, or after the last `;`, takes the statement before it. */
export function statementAt(text: string, offset: number): StatementAt | undefined {
  const real = spans(text);
  if (!real.length) return undefined;
  const hit = real.find((s) => offset >= s.from && offset <= s.to + 1) ?? [...real].reverse().find((s) => s.to < offset) ?? real[0];
  return hit ? { text: hit.text, start: hit.start, end: hit.end } : undefined;
}

export interface TableRef {
  /** `[catalog, schema, table]` */
  name: string[];
  alias?: string;
}

const NAME = String.raw`[A-Za-z_][\w$]*`;
const QUAL = `${NAME}(?:\\.${NAME}){2}`;
const NOT_ALIAS = new Set([
  "where", "group", "order", "having", "limit", "union", "intersect", "except", "window", "qualify", "join", "inner", "left", "right", "full", "outer",
  "cross", "natural", "on", "using", "as", "select", "from", "offset", "fetch", "tablesample", "pivot", "unpivot", "lateral",
]);

/** The three-part tables a statement reads (`from` and `join`, with commas), with their aliases. */
export function tableRefs(statement: string): TableRef[] {
  const { masked } = scan(statement);
  const refs: TableRef[] = [];
  const add = (q: string | undefined, alias: string | undefined) => {
    if (!q) return;
    const name = q.split(".");
    const a = alias && !NOT_ALIAS.has(alias.toLowerCase()) ? alias : undefined;
    if (!refs.some((r) => r.name.join(".") === name.join(".") && r.alias === a)) refs.push(a ? { name, alias: a } : { name });
  };
  for (const m of masked.matchAll(new RegExp(String.raw`\bjoin\s+(${QUAL})(?:\s+(?:as\s+)?(${NAME}))?`, "gi"))) add(m[1], m[2]);
  const clause = new RegExp(String.raw`\bfrom\b([\s\S]*?)(?=\b(?:where|group|order|having|limit|union|intersect|except|window|qualify|join|inner|left|right|full|cross|natural|on)\b|\)|$)`, "gi");
  for (const m of masked.matchAll(clause)) {
    for (const t of (m[1] ?? "").matchAll(new RegExp(String.raw`(?:^|,)\s*(${QUAL})(?:\s+(?:as\s+)?(${NAME}))?`, "g"))) add(t[1], t[2]);
  }
  return refs;
}

export type NameKind = "catalog" | "schema" | "table" | "column";

export interface CompletionContext {
  kind: NameKind;
  /** The parts typed before the last dot: `nyc.main.` gives `["nyc", "main"]`. */
  qualifier: string[];
  /** What has been typed of the name being completed. */
  prefix: string;
  /** For a column: the tables whose columns can be offered. */
  tables: string[][];
}

const TABLE_CLAUSES = new Set(["from", "join", "into", "update", "table"]);

/** What kind of name the cursor is on, or nothing when it is not on a name (inside a string or comment, in a number, after a quote). */
export function contextAt(text: string, offset: number): CompletionContext | undefined {
  const before = scan(text.slice(0, offset));
  if (before.inside) return undefined;
  const m = new RegExp(String.raw`((?:${NAME}\.)*)(${NAME})?$`).exec(before.masked);
  if (!m) return undefined;
  const typed = m[0];
  const start = before.masked.length - typed.length;
  if (start > 0 && /[\w$.]/.test(before.masked[start - 1] ?? "")) return undefined;
  const qualifier = (m[1] ?? "").split(".").filter(Boolean);
  const prefix = m[2] ?? "";
  const statement = statementAt(text, offset)?.text ?? "";
  const refs = tableRefs(statement);

  if (qualifier.length === 0) {
    const keyword = [...before.masked.slice(0, start).matchAll(/\b(select|from|join|where|on|group|order|having|limit|set|into|table|update|using|by|values)\b/gi)].pop()?.[1]?.toLowerCase();
    if (keyword && TABLE_CLAUSES.has(keyword)) return { kind: "catalog", qualifier, prefix, tables: [] };
    return { kind: "column", qualifier, prefix, tables: refs.map((r) => r.name) };
  }
  if (qualifier.length === 1) {
    const q = (qualifier[0] ?? "").toLowerCase();
    const ref = refs.find((r) => (r.alias ?? "").toLowerCase() === q) ?? refs.find((r) => !r.alias && (r.name[2] ?? "").toLowerCase() === q);
    if (ref) return { kind: "column", qualifier: [], prefix, tables: [ref.name] };
    return { kind: "schema", qualifier, prefix, tables: [] };
  }
  if (qualifier.length === 2) return { kind: "table", qualifier, prefix, tables: [] };
  if (qualifier.length === 3) return { kind: "column", qualifier: [], prefix, tables: [qualifier] };
  return undefined;
}

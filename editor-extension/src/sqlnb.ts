// The `.sqlnb` file: a small JSON notebook of SQL and Markdown cells, so a SQL notebook needs no kernel and no other extension. Pure.

export interface NotebookCell {
  kind: "code" | "markdown";
  source: string;
}

export interface SqlNotebook {
  /** The compute the notebook was last attached to, by id. */
  compute?: string;
  cells: NotebookCell[];
}

/** Reads a notebook file tolerantly: an empty or damaged file is an empty notebook with one SQL cell. */
export function parseSqlNotebook(text: string): SqlNotebook {
  const empty: SqlNotebook = { cells: [{ kind: "code", source: "" }] };
  if (!text.trim()) return empty;
  let raw: unknown;
  try {
    raw = JSON.parse(text);
  } catch {
    return empty;
  }
  if (typeof raw !== "object" || raw === null) return empty;
  const o = raw as { compute?: unknown; cells?: unknown };
  const cells = Array.isArray(o.cells)
    ? o.cells
        .filter((c): c is { kind?: unknown; source?: unknown } => typeof c === "object" && c !== null)
        .map((c): NotebookCell => ({ kind: c.kind === "markdown" ? "markdown" : "code", source: typeof c.source === "string" ? c.source : "" }))
    : [];
  return { compute: typeof o.compute === "string" && o.compute ? o.compute : undefined, cells: cells.length ? cells : empty.cells };
}

export function serializeSqlNotebook(nb: SqlNotebook): string {
  const out: Record<string, unknown> = {};
  if (nb.compute) out.compute = nb.compute;
  out.cells = nb.cells.map((c) => ({ kind: c.kind, source: c.source }));
  return `${JSON.stringify(out, null, 2)}\n`;
}

/** The statements of a cell: `%sql` and `%%sql` lines are dropped, and statements are split at `;` outside strings and comments by the caller. */
export function stripMagic(source: string): string {
  return source.replace(/^\s*%{1,2}sql\b[ \t]*/i, "");
}

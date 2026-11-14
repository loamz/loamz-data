// HTML for a result set in a notebook cell. Every value is escaped: a cell holds whatever someone put in a table. Pure.

import { cellText, type ResultSet } from "./model";

export function escapeHtml(s: string): string {
  return s.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;").replace(/"/g, "&quot;").replace(/'/g, "&#39;");
}

export const NOTEBOOK_ROWS = 500;

/** A small table with a line under it saying how many rows there are and whether some were left out. */
export function resultTableHtml(r: ResultSet, opts: { max?: number; seconds?: string } = {}): string {
  const max = opts.max ?? NOTEBOOK_ROWS;
  const shown = r.rows.slice(0, max);
  const head = r.columns.map((c) => `<th style="text-align:left;padding:2px 10px;border-bottom:1px solid #8884">${escapeHtml(c.name)} <small style="opacity:.6">${escapeHtml(c.type)}</small></th>`).join("");
  const body = shown
    .map((row) => `<tr>${row.map((v) => `<td style="padding:2px 10px;font-family:monospace${typeof v === "number" ? ";text-align:right" : ""}">${escapeHtml(cellText(v))}</td>`).join("")}</tr>`)
    .join("");
  const cut = r.rows.length > shown.length ? `, showing the first ${shown.length}` : "";
  const more = r.truncated ? " The server stopped at its row limit." : "";
  const took = opts.seconds ? ` in ${escapeHtml(opts.seconds)}` : "";
  return `<table style="border-collapse:collapse"><thead><tr>${head}</tr></thead><tbody>${body}</tbody></table><div style="opacity:.7;padding:4px 10px">${r.rows.length} row${r.rows.length === 1 ? "" : "s"}${cut}${took}.${more}</div>`;
}

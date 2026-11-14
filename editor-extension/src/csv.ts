// Rows as CSV or TSV. Pure.

import { cellText } from "./model";

/** Rows as CSV the way a spreadsheet reads it: quotes doubled, and a text cell that could be taken for a formula (`=`, `+`, `-`, `@`)
 * marked as text, so a value someone put in a table cannot run when the file is opened. */
export function toCsv(columns: { name: string }[], rows: unknown[][]): string {
  const cell = (v: unknown): string => {
    let text = cellText(v);
    if (typeof v === "string" && /^[=+\-@\t\r]/.test(text)) text = `'${text}`;
    return /[",\n\r]/.test(text) ? `"${text.replace(/"/g, '""')}"` : text;
  };
  return [columns.map((c) => cell(c.name)).join(","), ...rows.map((r) => r.map(cell).join(","))].join("\r\n");
}

/** Rows as tab-separated text, for pasting into a spreadsheet: tabs and line breaks inside a cell become spaces. */
export function toTsv(columns: { name: string }[], rows: unknown[][]): string {
  const cell = (v: unknown): string => cellText(v).replace(/[\t\r\n]+/g, " ");
  return [columns.map((c) => cell(c.name)).join("\t"), ...rows.map((r) => r.map(cell).join("\t"))].join("\n");
}

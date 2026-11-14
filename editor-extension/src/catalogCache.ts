// The catalog's names, kept for a minute so typing does not ask the server for every letter. Names are matched without regard to case, as SQL
// does. Pure: the calls are passed in.

import type { Securable, TableColumn } from "./model";

export interface CatalogSource {
  /** The children of a securable (`""` for the catalogs). */
  list(parent: string): Promise<Securable[]>;
  columns(tableId: string): Promise<TableColumn[]>;
  now(): number;
}

export interface Named {
  name: string;
  kind: Securable["kind"] | "column";
  detail?: string;
  id?: string;
}

const LIFE_MS = 60_000;

export class CatalogCache {
  private readonly held = new Map<string, { at: number; value: Promise<unknown> }>();

  constructor(
    private readonly src: CatalogSource,
    private readonly lifeMs = LIFE_MS,
  ) {}

  clear(): void {
    this.held.clear();
  }

  private once<T>(key: string, load: () => Promise<T>): Promise<T> {
    const hit = this.held.get(key);
    if (hit && this.src.now() - hit.at < this.lifeMs) return hit.value as Promise<T>;
    const value = load().catch((e: unknown) => {
      this.held.delete(key);
      throw e;
    });
    this.held.set(key, { at: this.src.now(), value });
    return value;
  }

  private children(parent: string): Promise<Securable[]> {
    return this.once(`list:${parent}`, () => this.src.list(parent));
  }

  private find(items: Securable[], name: string, kinds?: Securable["kind"][]): Securable | undefined {
    const n = name.toLowerCase();
    return items.find((s) => s.name.toLowerCase() === n && (!kinds || kinds.includes(s.kind)));
  }

  async catalogs(): Promise<Named[]> {
    return (await this.children("")).filter((s) => s.kind === "catalog").map((s) => ({ name: s.name, kind: s.kind, id: s.id }));
  }

  async schemas(catalog: string): Promise<Named[]> {
    const cat = this.find(await this.children(""), catalog, ["catalog"]);
    if (!cat) return [];
    return (await this.children(cat.id)).filter((s) => s.kind === "schema").map((s) => ({ name: s.name, kind: s.kind, id: s.id }));
  }

  /** Tables, views and volumes of a schema: what can follow `from`. */
  async tables(catalog: string, schema: string): Promise<Named[]> {
    const sch = await this.schemaOf(catalog, schema);
    if (!sch) return [];
    return (await this.children(sch.id))
      .filter((s) => s.kind === "table" || s.kind === "view")
      .map((s) => ({ name: s.name, kind: s.kind, id: s.id }));
  }

  async columns(table: string[]): Promise<Named[]> {
    const [catalog, schema, name] = table;
    if (!catalog || !schema || !name) return [];
    const sch = await this.schemaOf(catalog, schema);
    if (!sch) return [];
    const t = this.find(await this.children(sch.id), name, ["table"]);
    if (!t) return [];
    return (await this.once(`cols:${t.id}`, () => this.src.columns(t.id))).map((c) => ({ name: c.name, kind: "column" as const, detail: c.type }));
  }

  private async schemaOf(catalog: string, schema: string): Promise<Securable | undefined> {
    const cat = this.find(await this.children(""), catalog, ["catalog"]);
    if (!cat) return undefined;
    return this.find(await this.children(cat.id), schema, ["schema"]);
  }

  /** The names that fit a completion context, filtered by what has been typed. */
  async namesFor(ctx: { kind: "catalog" | "schema" | "table" | "column"; qualifier: string[]; prefix: string; tables: string[][] }): Promise<Named[]> {
    let all: Named[] = [];
    if (ctx.kind === "catalog") all = await this.catalogs();
    else if (ctx.kind === "schema") all = await this.schemas(ctx.qualifier[0] ?? "");
    else if (ctx.kind === "table") all = await this.tables(ctx.qualifier[0] ?? "", ctx.qualifier[1] ?? "");
    else {
      const seen = new Set<string>();
      for (const t of ctx.tables.slice(0, 6)) {
        for (const c of await this.columns(t)) {
          const k = c.name.toLowerCase();
          if (!seen.has(k)) {
            seen.add(k);
            all.push({ ...c, detail: `${c.detail ?? ""} · ${t[2] ?? ""}`.replace(/^ · /, "") });
          }
        }
      }
    }
    const p = ctx.prefix.toLowerCase();
    return all.filter((n) => n.name.toLowerCase().startsWith(p));
  }
}

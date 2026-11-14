import type { PrincipalType } from "./principals";

export type OwnerFilter = "all" | "mine" | string;

export type TimeFilter = "all" | "24h" | "7d" | "30d";

export interface FilterOptions<T> {
  searchQuery?: string;
  ownerFilter?: OwnerFilter;
  mySubject?: string;
  typeFilter?: string;
  timeFilter?: TimeFilter;
  getName?: (item: T) => string;
  getOwner?: (item: T) => string | undefined;
  getType?: (item: T) => string | undefined;
  getTimestamp?: (item: T) => number | undefined;
  getSearchableText?: (item: T) => string;
}

/** Filters a list of items based on search query, owner, type, and time window. */
export function filterItems<T>(items: T[], options: FilterOptions<T>): T[] {
  const query = options.searchQuery?.trim().toLowerCase() ?? "";
  const now = Date.now();
  const DAY_MS = 24 * 60 * 60 * 1000;

  return items.filter((item) => {
    // 1. Text search
    if (query) {
      const name = options.getName ? options.getName(item) : "";
      const extra = options.getSearchableText ? options.getSearchableText(item) : "";
      const haystack = `${name} ${extra}`.toLowerCase();
      if (!haystack.includes(query)) return false;
    }

    // 2. Owner filter
    if (options.ownerFilter && options.ownerFilter !== "all" && options.getOwner) {
      const owner = options.getOwner(item);
      if (options.ownerFilter === "mine") {
        if (!options.mySubject) return false;
        const myUser = `user:${options.mySubject}`;
        if (owner !== options.mySubject && owner !== myUser) return false;
      } else if (owner !== options.ownerFilter) {
        return false;
      }
    }

    // 3. Type filter
    if (options.typeFilter && options.typeFilter !== "all" && options.getType) {
      const type = options.getType(item);
      if (type !== options.typeFilter) return false;
    }

    // 4. Time filter
    if (options.timeFilter && options.timeFilter !== "all" && options.getTimestamp) {
      const ts = options.getTimestamp(item);
      if (!ts) return false;
      if (options.timeFilter === "24h" && now - ts > DAY_MS) return false;
      if (options.timeFilter === "7d" && now - ts > 7 * DAY_MS) return false;
      if (options.timeFilter === "30d" && now - ts > 30 * DAY_MS) return false;
    }

    return true;
  });
}

export type SortDirection = "asc" | "desc";

export interface SortGetter<T> {
  (item: T): string | number | undefined | null;
}

/** Sorts items by a column getter with specified direction. */
export function sortItems<T>(
  items: T[],
  getter: SortGetter<T>,
  direction: SortDirection = "asc"
): T[] {
  return [...items].sort((a, b) => {
    const valA = getter(a);
    const valB = getter(b);

    if (valA === valB) return 0;
    if (valA === undefined || valA === null) return 1;
    if (valB === undefined || valB === null) return -1;

    let res = 0;
    if (typeof valA === "number" && typeof valB === "number") {
      res = valA - valB;
    } else {
      res = String(valA).localeCompare(String(valB), undefined, { sensitivity: "base", numeric: true });
    }

    return direction === "asc" ? res : -res;
  });
}

export interface PaginationResult<T> {
  items: T[];
  total: number;
  page: number;
  pageSize: number;
  totalPages: number;
  startItem: number;
  endItem: number;
}

/** Paginates an array of items (0-indexed page). */
export function paginateItems<T>(items: T[], page: number, pageSize = 50): PaginationResult<T> {
  const total = items.length;
  const totalPages = Math.max(1, Math.ceil(total / pageSize));
  const validPage = Math.max(0, Math.min(page, totalPages - 1));
  const start = validPage * pageSize;
  const paginated = items.slice(start, start + pageSize);
  const startItem = total === 0 ? 0 : start + 1;
  const endItem = Math.min(start + pageSize, total);

  return {
    items: paginated,
    total,
    page: validPage,
    pageSize,
    totalPages,
    startItem,
    endItem,
  };
}

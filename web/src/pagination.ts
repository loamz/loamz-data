/**
 * Pure pagination and date filtering logic for runs tables.
 */

export interface PaginateOptions {
  /** 1-based page index (defaults to 1). */
  page?: number;
  /** Number of items per page (defaults to 20). */
  pageSize?: number;
  /** Filter runs whose start time (started_ms or created_ms) is strictly before this epoch ms timestamp. */
  startedBefore?: number | null;
}

export interface PageResult<T> {
  /** Items on current page. */
  items: T[];
  /** 1-based page number, clamped between 1 and totalPages. */
  page: number;
  /** Page size (default 20). */
  pageSize: number;
  /** Total items matching the startedBefore filter. */
  totalItems: number;
  /** Total number of pages (at least 1). */
  totalPages: number;
  /** Whether there is a subsequent page. */
  hasNext: boolean;
  /** Whether there is a preceding page. */
  hasPrev: boolean;
  /** 0-based index of the first item on this page. */
  startIndex: number;
  /** 0-based index of the last item on this page (exclusive). */
  endIndex: number;
}

/**
 * Paginates a list of runs, applying an optional startedBefore filter.
 */
export function paginateRuns<T extends { started_ms?: number; created_ms: number }>(
  all: T[],
  options: PaginateOptions = {}
): PageResult<T> {
  const pageSize = Math.max(1, options.pageSize ?? 20);

  // Apply startedBefore filter if specified
  const filtered = options.startedBefore != null
    ? all.filter((r) => {
        const time = r.started_ms && r.started_ms > 0 ? r.started_ms : r.created_ms;
        return time < (options.startedBefore as number);
      })
    : all;

  const totalItems = filtered.length;
  const totalPages = Math.max(1, Math.ceil(totalItems / pageSize));
  const rawPage = options.page ?? 1;
  const page = Math.max(1, Math.min(rawPage, totalPages));

  const startIndex = totalItems === 0 ? 0 : (page - 1) * pageSize;
  const endIndex = totalItems === 0 ? 0 : Math.min(startIndex + pageSize, totalItems);
  const items = totalItems === 0 ? [] : filtered.slice(startIndex, endIndex);

  return {
    items,
    page,
    pageSize,
    totalItems,
    totalPages,
    hasNext: page < totalPages,
    hasPrev: page > 1,
    startIndex,
    endIndex,
  };
}

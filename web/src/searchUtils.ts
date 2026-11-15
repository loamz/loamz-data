import type { Kind, SavedQuery, Schedule, SearchHit } from "./api";

export interface SearchResultItem {
  id: string;
  kind: Kind | "query" | "job";
  groupTitle: string;
  title: string;
  subtitle?: string;
  path: string;
  href: string;
}

export interface SearchGroup {
  groupTitle: string;
  items: SearchResultItem[];
}

/** Precedence order for grouping search results nicely in the palette. */
const KIND_PRECEDENCE: Record<string, number> = {
  table: 1,
  view: 2,
  volume: 3,
  query: 4,
  job: 5,
  pipeline: 5.5,
  experiment: 6,
  model: 7,
  prompt: 8,
  function: 9,
  schema: 10,
  catalog: 11,
};

const KIND_GROUP_NAMES: Record<string, string> = {
  table: "Tables",
  view: "Views",
  volume: "Volumes",
  query: "Saved Queries",
  job: "Jobs & Pipelines",
  pipeline: "Pipelines",
  experiment: "Experiments",
  model: "Models",
  prompt: "Prompts",
  function: "Functions",
  schema: "Schemas",
  catalog: "Catalogs",
};

/** Formats a catalog search hit into a normalized search result item. */
export function formatCatalogHit(hit: SearchHit): SearchResultItem {
  const group = KIND_GROUP_NAMES[hit.kind] ?? "Catalog Objects";
  const path = hit.kind === "pipeline" ? `/pipelines/${encodeURIComponent(hit.id)}` : `/catalog/${encodeURIComponent(hit.id)}`;
  return {
    id: hit.id,
    kind: hit.kind,
    groupTitle: group,
    title: hit.name,
    subtitle: hit.path && hit.path !== hit.name ? hit.path : undefined,
    path,
    href: path,
  };
}

/** Formats a saved query into a search result item. */
export function formatSavedQuery(q: SavedQuery): SearchResultItem {
  return {
    id: q.id,
    kind: "query",
    groupTitle: "Saved Queries",
    title: q.name,
    subtitle: q.sql ? (q.sql.length > 50 ? q.sql.slice(0, 50) + "…" : q.sql) : undefined,
    path: "/queries",
    href: "/queries",
  };
}

/** Formats a job/schedule into a search result item. */
export function formatJobSchedule(s: Schedule): SearchResultItem {
  return {
    id: s.id,
    kind: "job",
    groupTitle: "Jobs & Pipelines",
    title: s.name,
    subtitle: s.cadence ? `Schedule · ${s.cadence}` : "Job",
    path: `/jobs/${encodeURIComponent(s.id)}`,
    href: `/jobs/${encodeURIComponent(s.id)}`,
  };
}

/** Groups and sorts search results by their kind precedence. */
export function groupSearchResults(
  catalogHits: SearchHit[],
  queries: SavedQuery[],
  schedules: Schedule[]
): SearchGroup[] {
  const allItems: SearchResultItem[] = [
    ...catalogHits.map(formatCatalogHit),
    ...queries.map(formatSavedQuery),
    ...schedules.map(formatJobSchedule),
  ];

  const map = new Map<string, SearchResultItem[]>();
  for (const item of allItems) {
    const list = map.get(item.groupTitle);
    if (list) list.push(item);
    else map.set(item.groupTitle, [item]);
  }

  const groups: SearchGroup[] = Array.from(map.entries()).map(([groupTitle, items]) => ({
    groupTitle,
    items,
  }));

  // Sort groups by earliest item precedence
  groups.sort((a, b) => {
    const aKind = a.items[0]?.kind ?? "";
    const bKind = b.items[0]?.kind ?? "";
    const aOrder = KIND_PRECEDENCE[aKind] ?? 99;
    const bOrder = KIND_PRECEDENCE[bKind] ?? 99;
    return aOrder - bOrder;
  });

  return groups;
}

/** Flattens groups into a linear array of items for keyboard navigation (up/down/enter). */
export function flattenSearchGroups(groups: SearchGroup[]): SearchResultItem[] {
  return groups.flatMap((g) => g.items);
}

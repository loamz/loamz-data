import { ChevronDown, ChevronUp, ChevronsUpDown, MoreHorizontal, Search, type LucideIcon } from "lucide-react";
import React, { useMemo, useState } from "react";
import {
  Body,
  Button,
  DataTable,
  Input,
  Menu,
  MenuContent,
  MenuItem,
  MenuTrigger,
  ObjectHeader,
  Select,
  type Column,
  type Crumb,
} from "@/design";
import { Principal } from "./Principal";
import { when } from "@/format";
import {
  filterItems,
  paginateItems,
  sortItems,
  type OwnerFilter,
  type SortDirection,
  type TimeFilter,
} from "@/listPatternUtils";
import { go, type Route } from "@/route";

export interface CustomColumn<T> {
  key: string;
  header: string;
  cell: (item: T) => React.ReactNode;
  align?: "left" | "right";
  width?: "fit" | "fill" | number;
  sortable?: boolean;
  sortValue?: (item: T) => string | number | undefined | null;
}

export interface ListPatternProps<T> {
  title: string;
  icon?: LucideIcon;
  crumbs?: Crumb[];
  actions?: React.ReactNode;
  contextLine?: string;

  // Data
  items: T[];
  loading?: boolean;
  error?: Error | null;

  // Identity / Extraction
  getKey: (item: T) => string;
  getName: (item: T) => string;
  getHref?: (item: T) => Route | string;
  getIcon?: (item: T) => LucideIcon;
  getOwner?: (item: T) => string | undefined;
  getCreated?: (item: T) => number | undefined;
  getModified?: (item: T) => number | undefined;
  getType?: (item: T) => string | undefined;

  // Owner scoping
  mySubject?: string;

  // Custom columns and actions
  extraColumns?: CustomColumn<T>[];
  renderRowMenu?: (item: T) => React.ReactNode;
  onOpen?: (item: T) => void;

  // Filters config
  searchPlaceholder?: string;
  typeFilterOptions?: { value: string; label: string }[];
  emptyMessage?: string;
}

export function ListPattern<T>({
  title,
  icon: Icon,
  crumbs,
  actions,
  contextLine,
  items,
  loading,
  error,
  getKey,
  getName,
  getHref,
  getIcon,
  getOwner,
  getCreated,
  getModified,
  getType,
  mySubject,
  extraColumns = [],
  renderRowMenu,
  onOpen,
  searchPlaceholder = "Filter by name…",
  typeFilterOptions,
  emptyMessage = "No items yet.",
}: ListPatternProps<T>) {
  const [searchQuery, setSearchQuery] = useState("");
  const [ownerFilter, setOwnerFilter] = useState<OwnerFilter>("all");
  const [typeFilter, setTypeFilter] = useState("all");
  const [timeFilter, setTimeFilter] = useState<TimeFilter>("all");

  const [sortKey, setSortKey] = useState<string>("name");
  const [sortDirection, setSortDirection] = useState<SortDirection>("asc");
  const [page, setPage] = useState(0);

  // Filter items
  const filtered = useMemo(() => {
    return filterItems(items, {
      searchQuery,
      ownerFilter,
      mySubject,
      typeFilter,
      timeFilter,
      getName,
      getOwner,
      getType,
      getTimestamp: (item) => getModified?.(item) ?? getCreated?.(item),
    });
  }, [items, searchQuery, ownerFilter, mySubject, typeFilter, timeFilter, getName, getOwner, getType, getModified, getCreated]);

  // Sort items
  const sorted = useMemo(() => {
    if (sortKey === "name") {
      return sortItems(filtered, getName, sortDirection);
    }
    if (sortKey === "owner" && getOwner) {
      return sortItems(filtered, getOwner, sortDirection);
    }
    if (sortKey === "date") {
      return sortItems(filtered, (item) => getModified?.(item) ?? getCreated?.(item), sortDirection);
    }
    const customCol = extraColumns.find((c) => c.key === sortKey);
    if (customCol?.sortValue) {
      return sortItems(filtered, customCol.sortValue, sortDirection);
    }
    return filtered;
  }, [filtered, sortKey, sortDirection, getName, getOwner, getModified, getCreated, extraColumns]);

  // Paginate items (pages of 50)
  const pagination = useMemo(() => {
    return paginateItems(sorted, page, 50);
  }, [sorted, page]);

  // Handle sort click
  const toggleSort = (key: string) => {
    if (sortKey === key) {
      setSortDirection((prev) => (prev === "asc" ? "desc" : "asc"));
    } else {
      setSortKey(key);
      setSortDirection("asc");
    }
  };

  const sortIconFor = (key: string) => {
    if (sortKey !== key) {
      return <ChevronsUpDown className="size-3 text-muted/60" />;
    }
    return sortDirection === "asc" ? (
      <ChevronUp className="size-3 text-foreground" />
    ) : (
      <ChevronDown className="size-3 text-foreground" />
    );
  };

  // Build DataTable columns
  const tableColumns: Column<T>[] = [
    {
      key: "name",
      header: sortKey === "name" ? (sortDirection === "asc" ? "Name ↑" : "Name ↓") : "Name",
      width: "fill",
      cell: (item) => {
        const ItemIcon = getIcon?.(item) ?? Icon;
        const name = getName(item);
        const href = getHref?.(item);

        return (
          <span className="inline-flex min-w-0 items-center gap-2">
            {ItemIcon && <ItemIcon className="size-4 shrink-0 text-muted" aria-hidden />}
            {href ? (
              <a
                href={typeof href === "string" ? href : undefined}
                onClick={(e) => {
                  e.stopPropagation();
                  go(href);
                }}
                className="truncate font-medium text-foreground hover:text-accent hover:underline"
              >
                {name}
              </a>
            ) : (
              <span className="truncate font-medium text-foreground">{name}</span>
            )}
          </span>
        );
      },
    },
    ...extraColumns.map((c) => ({
      key: c.key,
      header:
        c.sortable && sortKey === c.key
          ? sortDirection === "asc"
            ? `${c.header} ↑`
            : `${c.header} ↓`
          : c.header,
      align: c.align,
      width: c.width,
      cell: c.cell,
    })),
    ...(getOwner
      ? [
          {
            key: "owner",
            header: sortKey === "owner" ? (sortDirection === "asc" ? "Owner ↑" : "Owner ↓") : "Owner",
            cell: (item: T) => {
              const o = getOwner(item);
              return o ? <Principal id={o} /> : <span className="text-muted">—</span>;
            },
          },
        ]
      : []),
    ...(getModified || getCreated
      ? [
          {
            key: "date",
            header:
              sortKey === "date"
                ? sortDirection === "asc"
                  ? `${getModified ? "Last modified" : "Created"} ↑`
                  : `${getModified ? "Last modified" : "Created"} ↓`
                : getModified
                ? "Last modified"
                : "Created",
            cell: (item: T) => {
              const ts = getModified?.(item) ?? getCreated?.(item);
              return <span className="text-xs text-muted">{ts ? when(ts) : "—"}</span>;
            },
          },
        ]
      : []),
    ...(renderRowMenu
      ? [
          {
            key: "menu",
            header: "",
            align: "right" as const,
            cell: (item: T) => (
              <div onClick={(e) => e.stopPropagation()}>{renderRowMenu(item)}</div>
            ),
          },
        ]
      : []),
  ];

  return (
    <Body>
      <div className="flex flex-col gap-1">
        <ObjectHeader icon={Icon} title={title} actions={actions} />
        {contextLine && <p className="text-xs text-muted">{contextLine}</p>}
      </div>

      {/* Filter and Search Bar */}
      <div className="flex flex-wrap items-center justify-between gap-2.5 pt-2">
        <div className="flex flex-wrap items-center gap-2">
          <div className="relative w-64">
            <Search className="pointer-events-none absolute left-2.5 top-1/2 -translate-y-1/2 size-3.5 text-muted" />
            <Input
              size="sm"
              value={searchQuery}
              onChange={(e) => {
                setSearchQuery(e.target.value);
                setPage(0);
              }}
              placeholder={searchPlaceholder}
              className="pl-8 text-xs"
            />
          </div>

          {/* Type filter chip / dropdown */}
          {typeFilterOptions && typeFilterOptions.length > 0 && (
            <Select
              size="sm"
              className="w-32"
              value={typeFilter}
              onValueChange={(v) => {
                setTypeFilter(v);
                setPage(0);
              }}
              options={[{ value: "all", label: "All types" }, ...typeFilterOptions]}
            />
          )}

          {/* Owner filter chip */}
          {getOwner && (
            <Select
              size="sm"
              className="w-32"
              value={ownerFilter}
              onValueChange={(v) => {
                setOwnerFilter(v);
                setPage(0);
              }}
              options={[
                { value: "all", label: "All owners" },
                ...(mySubject ? [{ value: "mine", label: "Owned by me" }] : []),
              ]}
            />
          )}

          {/* Time filter */}
          {(getModified || getCreated) && (
            <Select
              size="sm"
              className="w-32"
              value={timeFilter}
              onValueChange={(v) => {
                setTimeFilter(v as TimeFilter);
                setPage(0);
              }}
              options={[
                { value: "all", label: "All time" },
                { value: "24h", label: "Past 24 hours" },
                { value: "7d", label: "Past 7 days" },
                { value: "30d", label: "Past 30 days" },
              ]}
            />
          )}

          {/* Sort selector */}
          <Select
            size="sm"
            className="w-36"
            value={`${sortKey}-${sortDirection}`}
            onValueChange={(v) => {
              const [k, d] = v.split("-");
              if (k && d) {
                setSortKey(k);
                setSortDirection(d as SortDirection);
              }
            }}
            options={[
              { value: "name-asc", label: "Name (A–Z)" },
              { value: "name-desc", label: "Name (Z–A)" },
              ...(getOwner
                ? [
                    { value: "owner-asc", label: "Owner (A–Z)" },
                    { value: "owner-desc", label: "Owner (Z–A)" },
                  ]
                : []),
              ...(getModified || getCreated
                ? [
                    { value: "date-desc", label: "Newest first" },
                    { value: "date-asc", label: "Oldest first" },
                  ]
                : []),
            ]}
          />
        </div>

        {/* Count summary */}
        <span className="text-2xs text-muted">
          {sorted.length > 0
            ? `Showing ${pagination.startItem}–${pagination.endItem} of ${sorted.length}`
            : ""}
        </span>
      </div>

      {/* Main Table */}
      <DataTable
        columns={tableColumns}
        rows={pagination.items}
        rowKey={getKey}
        onOpen={(item) => {
          if (onOpen) onOpen(item);
          else {
            const h = getHref?.(item);
            if (h) go(h);
          }
        }}
        empty={
          loading
            ? "Loading…"
            : error
            ? error.message
            : searchQuery || ownerFilter !== "all" || typeFilter !== "all" || timeFilter !== "all"
            ? "No matching items."
            : emptyMessage
        }
      />

      {/* Pagination Controls (Pages of 50) */}
      {pagination.totalPages > 1 && (
        <div className="flex items-center justify-between border-t border-border pt-3">
          <span className="text-xs text-muted">
            Page {pagination.page + 1} of {pagination.totalPages}
          </span>
          <div className="flex items-center gap-1.5">
            <Button
              variant="secondary"
              size="sm"
              disabled={pagination.page === 0}
              onClick={() => setPage((p) => Math.max(0, p - 1))}
            >
              Previous
            </Button>
            <Button
              variant="secondary"
              size="sm"
              disabled={pagination.page >= pagination.totalPages - 1}
              onClick={() => setPage((p) => Math.min(pagination.totalPages - 1, p + 1))}
            >
              Next
            </Button>
          </div>
        </div>
      )}
    </Body>
  );
}

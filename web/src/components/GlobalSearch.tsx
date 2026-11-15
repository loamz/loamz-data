import {
  Box,
  Briefcase,
  Database,
  FileCode2,
  FlaskConical,
  Folder,
  FolderTree,
  MessageSquareQuote,
  Search,
  Table2,
  Variable,
  X,
  type LucideIcon,
} from "lucide-react";
import React, { useEffect, useMemo, useRef, useState } from "react";
import { Input, SearchField, useSidebarCollapsed } from "@/design";
import * as api from "@/api";
import { go } from "@/route";
import {
  flattenSearchGroups,
  groupSearchResults,
  type SearchGroup,
  type SearchResultItem,
} from "@/searchUtils";

const ICON_MAP: Record<string, LucideIcon> = {
  table: Table2,
  view: Table2,
  volume: Folder,
  schema: FolderTree,
  catalog: Database,
  experiment: FlaskConical,
  model: Box,
  prompt: MessageSquareQuote,
  function: Variable,
  query: FileCode2,
  job: Briefcase,
};

export function GlobalSearch({ ws, inSidebar }: { ws: string; inSidebar?: boolean }) {
  const collapsed = useSidebarCollapsed();
  const [open, setOpen] = useState(false);
  const [query, setQuery] = useState("");
  const [loading, setLoading] = useState(false);

  const [catalogHits, setCatalogHits] = useState<api.SearchHit[]>([]);
  const [savedQueries, setSavedQueries] = useState<api.SavedQuery[]>([]);
  const [schedules, setSchedules] = useState<api.Schedule[]>([]);

  const [selectedIndex, setSelectedIndex] = useState(0);
  const inputRef = useRef<HTMLInputElement>(null);

  // Global Ctrl+P / Cmd+P shortcut
  useEffect(() => {
    const handleKeyDown = (e: KeyboardEvent) => {
      if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "p") {
        e.preventDefault();
        setOpen(true);
      }
    };
    window.addEventListener("keydown", handleKeyDown);
    return () => window.removeEventListener("keydown", handleKeyDown);
  }, []);

  // Autofocus input when dialog opens
  useEffect(() => {
    if (open) {
      setSelectedIndex(0);
      const timer = setTimeout(() => {
        inputRef.current?.focus();
      }, 50);
      return () => clearTimeout(timer);
    } else {
      setQuery("");
      setCatalogHits([]);
      setSavedQueries([]);
      setSchedules([]);
    }
  }, [open]);

  // Debounced search when query changes
  useEffect(() => {
    const q = query.trim();
    if (!q) {
      setCatalogHits([]);
      setSavedQueries([]);
      setSchedules([]);
      setLoading(false);
      return;
    }

    setLoading(true);
    let cancelled = false;

    const timer = setTimeout(async () => {
      try {
        const [hits, queries, scheds] = await Promise.all([
          api.search(ws, { q }).catch(() => []),
          api.savedQueries(ws).catch(() => []),
          api.schedules(ws).catch(() => []),
        ]);

        if (cancelled) return;

        const filteredQueries = queries.filter((item) =>
          item.name.toLowerCase().includes(q.toLowerCase())
        );
        const filteredScheds = scheds.filter((item) =>
          item.name.toLowerCase().includes(q.toLowerCase())
        );

        setCatalogHits(hits);
        setSavedQueries(filteredQueries);
        setSchedules(filteredScheds);
        setSelectedIndex(0);
      } finally {
        if (!cancelled) setLoading(false);
      }
    }, 150);

    return () => {
      cancelled = true;
      clearTimeout(timer);
    };
  }, [query, ws]);

  // Grouped search results
  const groups: SearchGroup[] = useMemo(() => {
    if (!query.trim()) return [];
    return groupSearchResults(catalogHits, savedQueries, schedules);
  }, [query, catalogHits, savedQueries, schedules]);

  const flatItems: SearchResultItem[] = useMemo(() => {
    return flattenSearchGroups(groups);
  }, [groups]);

  const handleSelect = (item: SearchResultItem) => {
    setOpen(false);
    go(item.href);
  };

  const handleInputKeyDown = (e: React.KeyboardEvent) => {
    if (e.key === "Escape") {
      e.preventDefault();
      setOpen(false);
      return;
    }

    if (e.key === "ArrowDown") {
      e.preventDefault();
      if (flatItems.length > 0) {
        setSelectedIndex((prev) => (prev + 1) % flatItems.length);
      }
      return;
    }

    if (e.key === "ArrowUp") {
      e.preventDefault();
      if (flatItems.length > 0) {
        setSelectedIndex((prev) => (prev - 1 + flatItems.length) % flatItems.length);
      }
      return;
    }

    if (e.key === "Enter") {
      e.preventDefault();
      if (flatItems.length > 0) {
        const target = flatItems[selectedIndex] ?? flatItems[0];
        if (target) handleSelect(target);
      }
    }
  };

  return (
    <>
      {inSidebar ? (
        collapsed ? (
          <button
            type="button"
            onClick={() => setOpen(true)}
            aria-label="Search catalog, queries, jobs (Ctrl+P)"
            title="Search (Ctrl+P)"
            className="flex size-8 mx-auto cursor-pointer items-center justify-center rounded-md text-muted transition-colors hover:bg-card-hover hover:text-foreground focus-visible:outline-2 focus-visible:outline-accent"
          >
            <Search className="size-4" />
          </button>
        ) : (
          <button
            type="button"
            onClick={() => setOpen(true)}
            aria-label="Search catalog, queries, jobs"
            className="flex h-control-md w-full cursor-pointer items-center gap-2 rounded-md border border-border bg-background/50 px-2 text-xs text-muted transition-colors hover:border-border-hover hover:text-foreground focus-visible:outline-2 focus-visible:outline-accent"
          >
            <Search className="size-3.5 shrink-0 text-muted" aria-hidden />
            <span className="flex-1 truncate text-left">Search…</span>
            <kbd className="pointer-events-none rounded border border-border px-1 py-0.5 text-2xs text-muted">Ctrl P</kbd>
          </button>
        )
      ) : (
        <div className="w-full max-w-md mx-auto" onClick={() => setOpen(true)}>
          <SearchField
            placeholder="Search catalog, queries, jobs…"
            hint="Ctrl P"
            onFocus={() => setOpen(true)}
          />
        </div>
      )}

      {open && (
        <div
          role="dialog"
          aria-modal="true"
          aria-label="Global search"
          className="fixed inset-0 z-50 flex items-start justify-center bg-black/50 p-4 pt-16 backdrop-blur-xs"
          onClick={() => setOpen(false)}
        >
          <div
            className="flex max-h-[80vh] w-full max-w-xl flex-col overflow-hidden rounded-xl border border-border bg-card shadow-2xl"
            onClick={(e) => e.stopPropagation()}
          >
            {/* Search Input Bar */}
            <div className="flex items-center gap-2.5 border-b border-border px-3 py-2.5">
              <Search className="size-4 shrink-0 text-muted" aria-hidden />
              <input
                ref={inputRef}
                type="text"
                value={query}
                onChange={(e) => setQuery(e.target.value)}
                onKeyDown={handleInputKeyDown}
                placeholder="Search tables, volumes, queries, jobs, models…"
                className="flex-1 bg-transparent text-sm text-foreground placeholder:text-muted focus:outline-none"
              />
              {loading && <span className="text-2xs text-muted animate-pulse">Searching…</span>}
              <button
                type="button"
                onClick={() => setOpen(false)}
                className="rounded p-1 text-muted hover:text-foreground"
                aria-label="Close search"
              >
                <X className="size-4" />
              </button>
            </div>

            {/* Results / Empty state area */}
            <div className="scroll-area max-h-[60vh] overflow-y-auto p-2">
              {!query.trim() ? (
                <div className="py-12 text-center text-sm text-muted">
                  Type to search catalog tables, saved queries, jobs, and models across this workspace.
                </div>
              ) : flatItems.length === 0 ? (
                <div className="py-12 text-center text-sm text-muted">
                  {loading ? "Searching…" : `No matching results for "${query}".`}
                </div>
              ) : (
                <div className="flex flex-col gap-3">
                  {groups.map((group) => (
                    <div key={group.groupTitle} className="flex flex-col gap-1">
                      <div className="px-2 pt-1 text-2xs font-semibold uppercase tracking-wider text-muted">
                        {group.groupTitle}
                      </div>
                      <div className="flex flex-col gap-0.5">
                        {group.items.map((item) => {
                          const itemIndex = flatItems.indexOf(item);
                          const isSelected = itemIndex === selectedIndex;
                          const Icon = ICON_MAP[item.kind] ?? Database;

                          return (
                            <button
                              key={`${item.kind}-${item.id}`}
                              type="button"
                              onClick={() => handleSelect(item)}
                              onMouseEnter={() => setSelectedIndex(itemIndex)}
                              className={`flex w-full items-center gap-2.5 rounded-md px-2.5 py-1.5 text-left transition-colors ${
                                isSelected ? "bg-accent/20 text-foreground" : "hover:bg-card-hover text-foreground"
                              }`}
                            >
                              <Icon className="size-4 shrink-0 text-muted" aria-hidden />
                              <div className="min-w-0 flex-1">
                                <p className="truncate text-sm font-medium leading-tight">
                                  {item.title}
                                </p>
                                {item.subtitle && (
                                  <p className="truncate text-2xs text-muted leading-tight">
                                    {item.subtitle}
                                  </p>
                                )}
                              </div>
                            </button>
                          );
                        })}
                      </div>
                    </div>
                  ))}
                </div>
              )}
            </div>

            {/* Footer with keyboard hints */}
            <div className="flex items-center justify-between border-t border-border bg-sidebar/50 px-3 py-1.5 text-2xs text-muted">
              <span>
                <kbd className="rounded border border-border px-1">↑</kbd>{" "}
                <kbd className="rounded border border-border px-1">↓</kbd> to navigate ·{" "}
                <kbd className="rounded border border-border px-1">Enter</kbd> to open
              </span>
              <span>
                <kbd className="rounded border border-border px-1">Esc</kbd> to dismiss
              </span>
            </div>
          </div>
        </div>
      )}
    </>
  );
}

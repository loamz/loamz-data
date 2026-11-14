import { useEffect, useRef, useState } from "react";
import * as api from "@/api";
import { GROUPS, kindIcon } from "@/kinds";
import { TreeRow } from "./Tree";

/** The tables and functions you can reach, as a tree to click into the editor. Children are loaded when a row is opened. */
export function SchemaBrowser({
  ws,
  onPick,
  onNames,
}: {
  ws: string;
  onPick: (fullName: string) => void;
  onNames: (names: string[]) => void;
}) {
  const [roots, setRoots] = useState<api.Securable[] | null>(null);
  const [failed, setFailed] = useState("");
  const known = useRef(new Set<string>());

  useEffect(() => {
    let live = true;
    api.list(ws, "").then(
      (r) => live && setRoots(r),
      (e: Error) => live && setFailed(e.message),
    );
    return () => {
      live = false;
    };
  }, [ws]);

  // Completion learns each schema's tables and functions as they are opened.
  const learn = (names: string[]) => {
    names.forEach((n) => known.current.add(n));
    onNames([...known.current].sort());
  };

  return (
    <div className="scroll-area min-h-0 flex-1 px-2 pb-3" role="tree" aria-label="Catalog">
      {failed ? (
        <p className="px-2 py-2 text-xs text-danger">{failed}</p>
      ) : roots?.length === 0 ? (
        <p className="px-3 py-4 text-xs text-muted">No catalogs here yet.</p>
      ) : (
        <ul className="flex flex-col gap-px">
          {(roots ?? []).map((s) => (
            <Row
              key={s.id}
              ws={ws}
              item={s}
              path={[s.name]}
              depth={0}
              onPick={onPick}
              onTables={learn}
            />
          ))}
        </ul>
      )}
    </div>
  );
}

function Row({
  ws,
  item,
  path,
  depth,
  onPick,
  onTables,
}: {
  ws: string;
  item: api.Securable;
  path: string[];
  depth: number;
  onPick: (n: string) => void;
  onTables: (names: string[]) => void;
}) {
  const [open, setOpen] = useState(false);
  const [children, setChildren] = useState<api.Securable[] | null>(null);
  const Icon = kindIcon[item.kind];
  const isContainer = item.kind === "catalog" || item.kind === "schema";
  const isQueryable = item.kind === "table" || item.kind === "view" || item.kind === "function";

  const toggle = async () => {
    const next = !open;
    setOpen(next);
    if (next && children === null) {
      try {
        const got = await api.list(ws, item.id);
        setChildren(got);
        // A schema's tables and functions are what completion should know.
        onTables(
          got
            .filter((c) => c.kind === "table" || c.kind === "view" || c.kind === "function")
            .map((c) => [...path, c.name].join("."))
        );
      } catch {
        setChildren([]);
      }
    }
  };

  return (
    <li role="treeitem" aria-expanded={isContainer ? open : undefined}>
      <TreeRow
        depth={depth}
        icon={Icon}
        label={item.name}
        title={isQueryable ? `Insert ${path.join(".")}` : item.name}
        open={isContainer ? open : undefined}
        toggleLabel={`${open ? "Collapse" : "Expand"} ${item.name}`}
        onToggle={() => void toggle()}
        onOpen={() => (isContainer ? void toggle() : isQueryable && onPick(path.join(".")))}
      />
      {open && isContainer && (
        <ul className="flex flex-col gap-px">
          {children === null ? (
            <li
              className="py-1 text-2xs text-muted"
              style={{ paddingLeft: 26 + (depth + 1) * 12 }}
            >
              Loading…
            </li>
          ) : item.kind === "schema" ? (
            GROUPS.map((g) => {
              const of = (children ?? []).filter((k) => g.kinds.includes(k.kind));
              return (
                <SchemaGroup
                  key={g.label}
                  ws={ws}
                  group={g}
                  label={`${g.label} (${of.length})`}
                  depth={depth + 1}
                  items={of}
                  path={path}
                  onPick={onPick}
                />
              );
            })
          ) : children.length === 0 ? (
            <li
              className="py-1 text-2xs text-muted"
              style={{ paddingLeft: 26 + (depth + 1) * 12 }}
            >
              Nothing here yet
            </li>
          ) : (
            children.map((c) => (
              <Row
                key={c.id}
                ws={ws}
                item={c}
                path={[...path, c.name]}
                depth={depth + 1}
                onPick={onPick}
                onTables={onTables}
              />
            ))
          )}
        </ul>
      )}
    </li>
  );
}

function SchemaGroup({
  ws,
  group,
  label,
  depth,
  items,
  path,
  onPick,
}: {
  ws: string;
  group: { label: string; kinds: api.Kind[] };
  label: string;
  depth: number;
  items: api.Securable[];
  path: string[];
  onPick: (n: string) => void;
}) {
  const [open, setOpen] = useState(items.length > 0);
  const isMlflow =
    group.kinds.includes("experiment") ||
    group.kinds.includes("model") ||
    group.kinds.includes("prompt");
  const host = typeof window !== "undefined" ? window.location.host : "localhost";
  const trackingUrl = `https://${host}/api/v1/workspaces/${ws}/mlflow`;

  return (
    <li role="treeitem" aria-expanded={open}>
      <TreeRow
        depth={depth}
        label={label}
        open={open}
        toggleLabel={`${open ? "Collapse" : "Expand"} ${label}`}
        onToggle={() => setOpen(!open)}
        onOpen={() => setOpen(!open)}
      />
      {open && (
        <ul role="group" className="flex flex-col gap-px">
          {items.length === 0 ? (
            <li
              className="py-1.5 pr-2 text-2xs leading-relaxed text-muted"
              style={{ paddingLeft: 26 + depth * 12 }}
            >
              {isMlflow ? (
                <>
                  <span>Made with the MLflow client. Tracking address: </span>
                  <span className="break-all font-mono text-foreground">{trackingUrl}</span>
                </>
              ) : (
                <span>Nothing inside yet.</span>
              )}
            </li>
          ) : (
            items.map((s) => {
              const full = [...path, s.name].join(".");
              const isQueryable =
                s.kind === "table" || s.kind === "view" || s.kind === "function";
              return (
                <li key={s.id} role="treeitem">
                  <TreeRow
                    depth={depth + 1}
                    icon={kindIcon[s.kind]}
                    label={s.name}
                    title={isQueryable ? `Insert ${full}` : s.name}
                    onOpen={() => isQueryable && onPick(full)}
                  />
                </li>
              );
            })
          )}
        </ul>
      )}
    </li>
  );
}

import { Calendar, ChevronRight, Code2, FileCode, FileText, Folder, FolderOpen, Home, Loader2, MoreHorizontal, Play, Plus, RefreshCw, Trash2, Upload, Users, X } from "lucide-react";
import { useCallback, useEffect, useMemo, useState } from "react";
import * as api from "@/api";
import { Button, DataTable, Dialog, DialogContent, DialogFooter, FilePicker, Input, Menu, MenuContent, MenuItem, MenuTrigger, Page, PageEmpty, cn, confirmAction, toast, type Column } from "@/design";
import { bytes } from "@/format";
import { GitAccess } from "./GitAccess";
import { Mark } from "@/Mark";
import { RunFileJobDialog, type WorkspaceFileTarget } from "@/components/RunFileJobDialog";
import { go as goRoute } from "@/route";

type Root = "home" | "shared";
const ROOT_LABEL: Record<Root, string> = { home: "My files", shared: "Shared" };
/** Where each place is in the editor; the editor keeps them in step with the volumes. */
const IN_EDITOR: Record<Root, string> = {
  home: "/home/workspace/Home",
  shared: "/home/workspace/Shared",
};
const MARKER = ".loamz-keep";

interface Row {
  key: string;
  name: string;
  folder: boolean;
  path: string;
  size: number;
}

const lastKey = (ws: string) => `loamz.code.folder.${ws}`;
const remembered = (ws: string): string => {
  try {
    return localStorage.getItem(lastKey(ws)) || "/home/workspace";
  } catch {
    return "/home/workspace";
  }
};
const remember = (ws: string, folder: string) => {
  try {
    localStorage.setItem(lastKey(ws), folder);
  } catch {
    /* storage blocked: the next visit opens the home folder */
  }
};

/** Opening a session replaces the person's cookie, so two calls at once could leave the browser holding the older one. Calls that overlap
 * (React runs effects twice while developing, and a person can click twice) share one request. */
const opening = new Map<string, Promise<api.EditorSession>>();
function openSession(ws: string): Promise<api.EditorSession> {
  const running = opening.get(ws);
  if (running) return running;
  const call = api
    .openEditor(ws)
    .finally(() => setTimeout(() => opening.delete(ws), 1500));
  opening.set(ws, call);
  return call;
}

function Files({ ws, onOpenInCode }: { ws: string; onOpenInCode: (folder: string, file?: string) => void }) {
  const [places, setPlaces] = useState<api.CodePlaces | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [root, setRoot] = useState<Root | null>(null);
  const [path, setPath] = useState("");
  const [entries, setEntries] = useState<api.FileEntry[] | null>(null);
  const [filter, setFilter] = useState("");
  const [newFile, setNewFile] = useState<string | null>(null);
  const [jobFile, setJobFile] = useState<{ target: WorkspaceFileTarget; mode: "run" | "schedule" } | null>(null);

  useEffect(() => {
    api.codePlaces(ws).then(setPlaces, (e: unknown) => setError(e instanceof Error ? e.message : "Could not load your files."));
  }, [ws]);

  const volume = root && places ? places[root].id : null;
  const load = useCallback(() => {
    if (!volume) return;
    setEntries(null);
    api.files(ws, volume).then(setEntries, (e: unknown) => toast.error("Could not list the files", e instanceof Error ? e.message : ""));
  }, [ws, volume]);
  useEffect(load, [load]);

  const rows: Row[] = useMemo(() => {
    const here = path ? `${path}/` : "";
    const folders = new Map<string, Row>();
    const files: Row[] = [];
    for (const e of entries ?? []) {
      if (!e.path.startsWith(here)) continue;
      const rest = e.path.slice(here.length);
      const slash = rest.indexOf("/");
      if (slash >= 0) {
        const name = rest.slice(0, slash);
        const f = folders.get(name) ?? { key: `d:${name}`, name, folder: true, path: `${here}${name}`, size: 0 };
        f.size += e.size;
        folders.set(name, f);
      } else if (rest !== MARKER) {
        files.push({ key: `f:${rest}`, name: rest, folder: false, path: e.path, size: e.size });
      }
    }
    const q = filter.trim().toLowerCase();
    const all = [...[...folders.values()].sort((a, b) => a.name.localeCompare(b.name)), ...files.sort((a, b) => a.name.localeCompare(b.name))];
    return q ? all.filter((r) => r.name.toLowerCase().includes(q)) : all;
  }, [entries, path, filter]);

  if (error) {
    return (
      <Page title="Files">
        <PageEmpty icon={Folder} title="Could not load your files">{error}</PageEmpty>
      </Page>
    );
  }

  const go = (r: Root | null, p = "") => {
    setRoot(r);
    setPath(p);
    setFilter("");
  };
  const crumbs: { label: string; onClick?: () => void }[] = [{ label: "Workspace", onClick: root ? () => go(null) : undefined }];
  if (root) {
    const parts = path ? path.split("/") : [];
    crumbs.push({ label: ROOT_LABEL[root], onClick: parts.length ? () => go(root) : undefined });
    parts.forEach((part, i) => crumbs.push({ label: part, onClick: i < parts.length - 1 ? () => go(root, parts.slice(0, i + 1).join("/")) : undefined }));
  }
  const inEditor = (sub: string) => `${root ? IN_EDITOR[root] : ""}${sub ? `/${sub}` : ""}`;

  const upload = async (files: File[]) => {
    if (!volume) return;
    try {
      for (const f of files) await api.upload(ws, volume, path ? `${path}/${f.name}` : f.name, f);
      toast.success(files.length === 1 ? `Uploaded ${files[0]?.name}` : `Uploaded ${files.length} files`);
      load();
    } catch (e) {
      toast.error("Could not upload", e instanceof Error ? e.message : "");
    }
  };
  const create = async () => {
    const name = (newFile ?? "").trim().replace(/^\/+/, "");
    if (!volume || !name) return;
    try {
      await api.upload(ws, volume, path ? `${path}/${name}` : name, new Blob([""]));
      setNewFile(null);
      load();
      onOpenInCode(inEditor(path), name.includes("/") ? undefined : name);
    } catch (e) {
      toast.error("Could not create the file", e instanceof Error ? e.message : "");
    }
  };
  const remove = async (r: Row) => {
    if (!volume) return;
    const ok = await confirmAction({ title: `Delete ${r.name}?`, description: r.folder ? "Everything inside it goes too." : "This cannot be undone.", confirmLabel: "Delete", danger: true });
    if (!ok) return;
    try {
      const targets = r.folder ? (entries ?? []).filter((e) => e.path.startsWith(`${r.path}/`)).map((e) => e.path) : [r.path];
      for (const t of targets) await api.removeFile(ws, volume, t);
      load();
    } catch (e) {
      toast.error("Could not delete", e instanceof Error ? e.message : "");
    }
  };

  const columns: Column<Row | { key: string; root: Root }>[] = root
    ? [
        {
          key: "name",
          header: "Name",
          width: "fill",
          cell: (r) => {
            const row = r as Row;
            const Icon = row.folder ? Folder : /\.(py|sql|ipynb)$/i.test(row.name) ? FileCode : FileText;
            return (
              <span className="inline-flex min-w-0 items-center gap-2">
                <Icon className="size-4 shrink-0 text-muted" aria-hidden />
                <span className="truncate font-medium text-foreground">{row.name}</span>
              </span>
            );
          },
        },
        { key: "size", header: "Size", align: "right", cell: (r) => (r as Row).size ? bytes((r as Row).size) : "" },
        {
          key: "actions",
          header: "",
          align: "right",
          cell: (r) => {
            const row = r as Row;
            const runnable = !row.folder && /\.(py|sql)$/i.test(row.name) && !!volume;
            return (
              <span className="inline-flex items-center gap-1" onClick={(e) => e.stopPropagation()}>
                {runnable && (
                  <Menu>
                    <MenuTrigger asChild>
                      <Button size="icon-sm" variant="ghost" aria-label={`Actions for ${row.name}`}>
                        <MoreHorizontal />
                      </Button>
                    </MenuTrigger>
                    <MenuContent align="end">
                      <MenuItem onClick={() => setJobFile({ target: { volume: volume!, path: row.path, name: row.name }, mode: "run" })}>
                        <Play /> Run
                      </MenuItem>
                      <MenuItem onClick={() => setJobFile({ target: { volume: volume!, path: row.path, name: row.name }, mode: "schedule" })}>
                        <Calendar /> Schedule
                      </MenuItem>
                      <MenuItem onClick={() => onOpenInCode(inEditor(path), row.name)}>
                        <Code2 /> Open in Code
                      </MenuItem>
                      <MenuItem className="text-danger" onClick={() => void remove(row)}>
                        <Trash2 /> Delete
                      </MenuItem>
                    </MenuContent>
                  </Menu>
                )}
                {!runnable && (
                  <>
                    <Button size="sm" variant="ghost" onClick={() => (row.folder ? onOpenInCode(inEditor(row.path)) : onOpenInCode(inEditor(path), row.name))} title={row.folder ? "Open this folder in the editor" : "Open this file in the editor"}>
                      <Code2 /> Open in Code
                    </Button>
                    <Button size="icon-sm" variant="ghost" aria-label={`Delete ${row.name}`} onClick={() => void remove(row)}>
                      <Trash2 />
                    </Button>
                  </>
                )}
              </span>
            );
          },
        },
      ]
    : [
        {
          key: "name",
          header: "Name",
          width: "fill",
          cell: (r) => {
            const k = (r as { root: Root }).root;
            const Icon = k === "home" ? Home : Users;
            return (
              <span className="inline-flex items-center gap-2">
                <Icon className="shrink-0 text-muted" aria-hidden />
                <span className="font-medium text-accent">{ROOT_LABEL[k]}</span>
                <span className="text-xs text-muted">{k === "home" ? "only you can see these" : "everyone in this workspace"}</span>
              </span>
            );
          },
        },
      ];

  return (
    <div className="flex flex-col gap-5 p-6">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div className="flex flex-col gap-1">
          <ol className="flex flex-wrap items-center gap-1.5 text-sm">
            {crumbs.map((c, i) => (
              <li key={`${i}-${c.label}`} className="inline-flex items-center gap-1.5">
                {i > 0 && <ChevronRight className="size-4 text-muted" aria-hidden />}
                {c.onClick ? (
                  <button
                    type="button"
                    className="cursor-pointer font-medium text-muted transition-colors hover:text-foreground"
                    onClick={c.onClick}
                  >
                    {c.label}
                  </button>
                ) : (
                  <span className={i === crumbs.length - 1 ? "text-lg font-semibold tracking-tight text-foreground" : "text-muted"}>
                    {c.label}
                  </span>
                )}
              </li>
            ))}
          </ol>
          {!root && <p className="text-xs text-muted">Browse workspace folders or open a folder directly in the editor.</p>}
        </div>
        <div className="flex flex-wrap items-center gap-2">
          <GitAccess ws={ws} />
          {root && (
            <>
            <Button variant="secondary" size="sm" onClick={() => onOpenInCode(inEditor(path))}>
              <FolderOpen className="size-4" /> Open this folder in Code
            </Button>
            {rows.some((r) => !r.folder && /\.(py|sql)$/i.test(r.name)) && volume && (
              <Menu>
                <MenuTrigger asChild>
                  <Button variant="secondary" size="sm">
                    <Play className="size-4" /> Run / Schedule
                  </Button>
                </MenuTrigger>
                <MenuContent align="end">
                  {rows
                    .filter((r) => !r.folder && /\.(py|sql)$/i.test(r.name))
                    .map((r) => (
                      <MenuItem
                        key={`run-${r.key}`}
                        onClick={() => setJobFile({ target: { volume, path: r.path, name: r.name }, mode: "run" })}
                      >
                        <Play className="size-4" /> Run {r.name}
                      </MenuItem>
                    ))}
                  {rows
                    .filter((r) => !r.folder && /\.(py|sql)$/i.test(r.name))
                    .map((r) => (
                      <MenuItem
                        key={`sched-${r.key}`}
                        onClick={() => setJobFile({ target: { volume, path: r.path, name: r.name }, mode: "schedule" })}
                      >
                        <Calendar className="size-4" /> Schedule {r.name}
                      </MenuItem>
                    ))}
                </MenuContent>
              </Menu>
            )}
            <Button variant="secondary" size="sm" onClick={() => setNewFile("")}>
              <Plus className="size-4" /> New file
            </Button>
            <FilePicker variant="secondary" size="sm" onFiles={(f) => void upload(f)}>
              <Upload className="size-4" /> Upload
            </FilePicker>
            <Button variant="ghost" size="icon-sm" aria-label="Refresh" onClick={load}>
              <RefreshCw className="size-4" />
            </Button>
            </>
          )}
        </div>
      </div>
      {!places ? (
        <p className="flex items-center gap-2 text-sm text-muted"><Loader2 className="size-4 animate-spin" aria-hidden /> Loading…</p>
      ) : root ? (
        <DataTable
          columns={columns}
          rows={rows}
          rowKey={(r) => (r as Row).key}
          onOpen={(r) => ((r as Row).folder ? go(root, (r as Row).path) : onOpenInCode(inEditor(path), (r as Row).name))}
          filter={filter}
          onFilter={setFilter}
          count={entries ? `${rows.length} item${rows.length === 1 ? "" : "s"}` : "Loading…"}
          empty={entries ? "Nothing here yet. Upload a file, or create one and write it in Code." : "Loading…"}
        />
      ) : (
        <div className="grid max-w-4xl gap-4 sm:grid-cols-2">
          {(["home", "shared"] as Root[]).map((k) => {
            const Icon = k === "home" ? Home : Users;
            const desc = k === "home" ? "Only you can see these files." : "Shared with everyone in this workspace.";
            return (
              <div
                key={k}
                className="flex flex-col justify-between gap-4 rounded-xl border border-border bg-card p-5 transition-colors hover:border-border-hover"
              >
                <button
                  type="button"
                  onClick={() => go(k)}
                  className="flex cursor-pointer items-start gap-3 text-left focus-visible:outline-2 focus-visible:outline-accent"
                >
                  <span className="flex size-10 shrink-0 items-center justify-center rounded-lg border border-border bg-card-hover text-foreground">
                    <Icon className="size-4" aria-hidden />
                  </span>
                  <div className="min-w-0 flex-1">
                    <p className="text-sm font-semibold text-foreground">{ROOT_LABEL[k]}</p>
                    <p className="mt-1 text-xs text-muted">{desc}</p>
                  </div>
                </button>
                <div className="flex items-center justify-between gap-2 border-t border-border pt-3">
                  <Button variant="secondary" size="sm" onClick={() => go(k)}>
                    <Folder className="size-4" /> Browse files
                  </Button>
                  <Button variant="ghost" size="sm" onClick={() => onOpenInCode(IN_EDITOR[k])}>
                    <Code2 className="size-4" /> Open in Code
                  </Button>
                </div>
              </div>
            );
          })}
        </div>
      )}

      <Dialog open={newFile !== null} onOpenChange={(o) => !o && setNewFile(null)}>
        <DialogContent title="New file" description={`In ${root ? ROOT_LABEL[root] : ""}${path ? ` / ${path}` : ""}. It opens in Code.`}>
          <form className="mt-4 space-y-4" onSubmit={(e) => { e.preventDefault(); void create(); }}>
            <Input autoFocus value={newFile ?? ""} onChange={(e) => setNewFile(e.target.value)} placeholder="clean.py" aria-label="File name" />
            <DialogFooter>
              <Button type="button" variant="secondary" onClick={() => setNewFile(null)}>Cancel</Button>
              <Button type="submit" variant="primary" disabled={!(newFile ?? "").trim()}>Create</Button>
            </DialogFooter>
          </form>
        </DialogContent>
      </Dialog>

      <RunFileJobDialog
        ws={ws}
        open={jobFile !== null}
        onOpenChange={(o) => !o && setJobFile(null)}
        file={jobFile?.target ?? null}
        initialMode={jobFile?.mode ?? "run"}
        onRunStarted={(r) => {
          toast.success("Job started");
          goRoute({ screen: "run", ws, id: r.id });
        }}
        onScheduleCreated={(s) => {
          toast.success("Schedule created", s.name);
          goRoute({ screen: "job", ws, id: s.id });
        }}
      />
    </div>
  );
}

/** Open folder, as in VS Code: walk through your files and the shared ones, and open the folder you are in. */
function FolderPicker({ ws, onClose, onPick }: { ws: string; onClose: () => void; onPick: (folder: string) => void }) {
  const [places, setPlaces] = useState<api.CodePlaces | null>(null);
  const [root, setRoot] = useState<Root | null>(null);
  const [path, setPath] = useState("");
  const [entries, setEntries] = useState<api.FileEntry[] | null>(null);
  useEffect(() => {
    api.codePlaces(ws).then(setPlaces, () => undefined);
  }, [ws]);
  const volume = root && places ? places[root].id : null;
  useEffect(() => {
    if (!volume) return;
    let live = true;
    setEntries(null);
    api.files(ws, volume).then(
      (e) => live && setEntries(e),
      () => live && setEntries([]),
    );
    return () => {
      live = false;
    };
  }, [ws, volume]);
  const subfolders = useMemo(() => {
    const here = path ? `${path}/` : "";
    const names = new Set<string>();
    for (const e of entries ?? []) {
      if (!e.path.startsWith(here)) continue;
      const rest = e.path.slice(here.length);
      const slash = rest.indexOf("/");
      if (slash > 0) names.add(rest.slice(0, slash));
    }
    return [...names].sort((x, y) => x.localeCompare(y));
  }, [entries, path]);
  const parts = path ? path.split("/") : [];
  const chosen = root ? (path ? `${IN_EDITOR[root]}/${path}` : IN_EDITOR[root]) : "/home/workspace";
  const crumb = (label: string, onClick: () => void, last: boolean) => (
    <span key={label + onClick.toString().length} className="inline-flex items-center gap-1">
      <button type="button" disabled={last} onClick={onClick} className={cn("max-w-40 truncate rounded px-1 py-0.5", last ? "font-medium text-foreground" : "cursor-pointer text-accent hover:underline")}>
        {label}
      </button>
      {!last && <ChevronRight className="size-3.5 text-muted" aria-hidden />}
    </span>
  );
  const rowClass = "flex w-full cursor-pointer items-center gap-2 px-3 py-2 text-left text-sm hover:bg-card-hover";
  return (
    <Dialog open onOpenChange={(o) => !o && onClose()}>
      <DialogContent title="Open folder" description="Pick a folder to open in its own editor window.">
        <div className="mt-3 flex min-h-6 flex-wrap items-center gap-0.5 text-sm" aria-label="Where you are">
          {crumb("Workspace", () => { setRoot(null); setPath(""); }, !root)}
          {root && crumb(ROOT_LABEL[root], () => setPath(""), parts.length === 0)}
          {parts.map((name, i) => crumb(name, () => setPath(parts.slice(0, i + 1).join("/")), i === parts.length - 1))}
        </div>
        <div className="mt-2 h-64 overflow-auto rounded-md border border-border bg-card" role="listbox" aria-label="Folders">
          {!places ? (
            <p className="flex items-center gap-2 p-3 text-sm text-muted"><Loader2 className="animate-spin" aria-hidden /> Loading…</p>
          ) : !root ? (
            <>
              <button type="button" className={rowClass} onClick={() => onPick("/home/workspace")}><FolderOpen className="text-muted" aria-hidden /> Everything <span className="ml-auto text-xs text-muted">open all of it</span></button>
              {(["home", "shared"] as Root[]).map((r) => (
                <button key={r} type="button" className={rowClass} onClick={() => setRoot(r)}>
                  {r === "home" ? <Home className="text-muted" aria-hidden /> : <Users className="text-muted" aria-hidden />} {ROOT_LABEL[r]}
                  <ChevronRight className="ml-auto text-muted" aria-hidden />
                </button>
              ))}
            </>
          ) : entries === null ? (
            <p className="flex items-center gap-2 p-3 text-sm text-muted"><Loader2 className="animate-spin" aria-hidden /> Loading…</p>
          ) : subfolders.length === 0 ? (
            <p className="p-3 text-sm text-muted">No folders in here. You can open this one.</p>
          ) : (
            subfolders.map((name) => (
              <button key={name} type="button" className={rowClass} onClick={() => setPath(path ? `${path}/${name}` : name)}>
                <Folder className="text-muted" aria-hidden /> <span className="truncate">{name}</span>
                <ChevronRight className="ml-auto text-muted" aria-hidden />
              </button>
            ))
          )}
        </div>
        <DialogFooter>
          <Button type="button" variant="secondary" onClick={onClose}>Cancel</Button>
          <Button type="button" variant="primary" disabled={!root} onClick={() => onPick(chosen)}>
            Open {root ? (parts.length ? parts[parts.length - 1] : ROOT_LABEL[root]) : "a folder"}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}

/** The person's own editor: opens or wakes it, and says how it is doing. One editor serves any number of windows. */
function useEditor(
  ws: string,
  wanted: boolean,
): {
  session: api.EditorSession | null;
  error: string | null;
  retry: () => void;
} {
  const [session, setSession] = useState<api.EditorSession | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [attempt, setAttempt] = useState(0);
  useEffect(() => {
    if (!wanted) return;
    let live = true;
    let timer: ReturnType<typeof setTimeout> | undefined;
    const again = () => {
      openSession(ws).then(
        (s) => {
          if (!live) return;
          setSession(s);
          setError(null);
          if (s.state === "starting") timer = setTimeout(again, 2000);
        },
        (e: unknown) => {
          if (live)
            setError(
              e instanceof Error
                ? e.message
                : "The editor could not be opened.",
            );
        },
      );
    };
    setSession(null);
    again();
    return () => {
      live = false;
      if (timer) clearTimeout(timer);
    };
  }, [ws, attempt, wanted]);
  return { session, error, retry: () => setAttempt((n) => n + 1) };
}

interface EditorWindow {
  id: string;
  folder: string;
  file?: string;
}

/** The tab that is always there: the folders and files. Every other tab is an editor window. */
const FILES = "files";
const windowsKey = (ws: string) => `loamz.code.windows.${ws}`;
const nameOf = (folder: string) =>
  folder === "/home/workspace"
    ? "Everything"
    : folder.split("/").pop() || folder;
let counter = 0;
const newId = () => `w${Date.now().toString(36)}${counter++}`;

function loadWindows(ws: string): { windows: EditorWindow[]; active: string } {
  let windows: EditorWindow[] = [];
  try {
    windows = (
      JSON.parse(localStorage.getItem(windowsKey(ws)) ?? "[]") as EditorWindow[]
    )
      .filter((w) => typeof w.folder === "string")
      .map(({ id, folder }) => ({ id, folder }));
  } catch {
    windows = [];
  }
  return { windows, active: FILES };
}

/** Workspace: one tab bar. The first tab is always your files and the shared ones as folders to walk through; each other tab is an editor
 * window (VS Code in the browser) on one folder, opened from "Open in Code" or +, minimized back to Files or closed on its own. They all
 * run in the one editor, which knows who the person is; see docs/proposals/0010-workspace-and-git.md. */
export function Workspace({ ws }: { ws: string; me?: unknown }) {
  const [windows, setWindows] = useState(() => loadWindows(ws).windows);
  const [active, setActive] = useState(FILES);
  const { session, error, retry } = useEditor(ws, windows.length > 0);
  const [picking, setPicking] = useState(false);
  useEffect(() => {
    try {
      localStorage.setItem(
        windowsKey(ws),
        JSON.stringify(windows.map(({ id, folder }) => ({ id, folder }))),
      );
    } catch {
      /* storage blocked: windows are not remembered */
    }
  }, [ws, windows]);

  /** Opens a folder (and maybe a file in it) in a window of its own, or brings its window forward. */
  const open = (folder: string, file?: string) => {
    remember(ws, folder);
    const found = windows.find((w) => w.folder === folder);
    if (found) {
      if (file)
        setWindows((all) =>
          all.map((w) => (w.id === found.id ? { ...w, file } : w)),
        );
      setActive(found.id);
      return;
    }
    const w: EditorWindow = { id: newId(), folder, file };
    setWindows((all) => [...all, w]);
    setActive(w.id);
  };
  /** Closing a tab is immediate, as in a browser: the editor keeps unsaved changes until the folder is opened again. */
  const close = (id: string) => {
    setWindows((all) => all.filter((w) => w.id !== id));
    setActive(FILES);
  };

  const current = windows.find((w) => w.id === active);
  return (
    <div className="flex h-full min-h-0 flex-col">
      {picking && (
        <FolderPicker
          ws={ws}
          onClose={() => setPicking(false)}
          onPick={(folder) => {
            setPicking(false);
            open(folder);
          }}
        />
      )}
      <div
        className="flex h-10 shrink-0 items-center justify-between border-b border-border bg-background/60 px-3"
        role="tablist"
        aria-label="Workspace tabs"
      >
        <div className="flex min-w-0 items-center gap-1.5">
          <TabButton
            selected={!current}
            onClick={() => setActive(FILES)}
            title="Your files and the shared ones"
          >
            <Folder className="size-4 shrink-0" aria-hidden />
            <span>Files</span>
          </TabButton>
          {windows.map((w) => (
            <TabButton
              key={w.id}
              selected={w.id === active}
              onClick={() => setActive(w.id)}
              title={w.folder}
              onClose={() => close(w.id)}
              closeLabel={`Close ${nameOf(w.folder)}`}
            >
              <Code2 className="size-4 shrink-0" aria-hidden />
              <span className="truncate">{nameOf(w.folder)}</span>
            </TabButton>
          ))}
          <button
            type="button"
            aria-label="Open a folder in the editor"
            title="Open a folder in a new editor window"
            onClick={() => setPicking(true)}
            className="flex size-7 cursor-pointer items-center justify-center rounded-md text-muted transition-colors hover:bg-card-hover hover:text-foreground"
          >
            <Plus className="size-4" />
          </button>
        </div>
      </div>
      <div className="relative min-h-0 flex-1">
        <div className={cn("h-full overflow-auto", current && "hidden")}>
          <Files ws={ws} onOpenInCode={open} />
        </div>
        {windows.length > 0 &&
          (error || session?.state === "failed"
            ? current && (
                <Page title="Code">
                  <PageEmpty
                    icon={Code2}
                    title="Your editor could not be started"
                    action={<Button onClick={retry}>Try again</Button>}
                  >
                    {error ??
                      "The editor service did not start. Ask an administrator to check it."}
                  </PageEmpty>
                </Page>
              )
            : !session || session.state === "starting"
              ? current && (
                  <div className="flex h-full items-center justify-center gap-2 text-sm text-muted">
                    <Loader2 className="animate-spin" aria-hidden /> Starting
                    your editor…
                  </div>
                )
              : windows.map((w) => (
                  <iframe
                    key={w.id}
                    title={`Workspace editor for ${ws}: ${nameOf(w.folder)}`}
                    src={`${session.url}?${editorQuery(w)}`}
                    className={cn(
                      "absolute inset-0 h-full w-full border-0 bg-background",
                      w.id !== active && "hidden",
                    )}
                    allow="clipboard-read; clipboard-write; fullscreen"
                  />
                )))}
      </div>
    </div>
  );
}

function TabButton({
  selected,
  onClick,
  title,
  onClose,
  closeLabel,
  children,
}: {
  selected: boolean;
  onClick: () => void;
  title: string;
  /** A tab that can be closed has an x, as in a browser. */
  onClose?: () => void;
  closeLabel?: string;
  children: React.ReactNode;
}) {
  return (
    <div
      className={cn(
        "group/tab flex h-7 max-w-48 items-center rounded-md border text-xs transition-colors",
        selected
          ? "border-border bg-card font-medium text-foreground shadow-sm"
          : "border-transparent text-muted hover:bg-card-hover hover:text-foreground",
      )}
    >
      <button
        type="button"
        role="tab"
        aria-selected={selected}
        onClick={onClick}
        title={title}
        className={cn("flex h-full min-w-0 cursor-pointer items-center gap-1.5 pl-2", onClose ? "pr-1" : "pr-2")}
      >
        {children}
      </button>
      {onClose && (
        <button
          type="button"
          aria-label={closeLabel ?? "Close"}
          title={closeLabel ?? "Close"}
          onClick={onClose}
          className={cn(
            "mr-0.5 flex size-4 shrink-0 cursor-pointer items-center justify-center rounded text-muted hover:bg-black/15 hover:text-foreground",
            !selected && "opacity-0 focus-visible:opacity-100 group-hover/tab:opacity-100",
          )}
        >
          <X className="size-3" />
        </button>
      )}
    </div>
  );
}

function editorQuery(w: EditorWindow): string {
  const q = new URLSearchParams({ folder: w.folder });
  if (w.file)
    q.set(
      "payload",
      JSON.stringify([
        ["openFile", `vscode-remote://${location.host}${w.folder}/${w.file}`],
      ]),
    );
  return q.toString();
}

export default Workspace;

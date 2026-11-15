import { ChevronRight, Code2, FileCode, FileText, Folder, FolderOpen, Home, Loader2, Minus, Plus, RefreshCw, Trash2, Upload, Users, X } from "lucide-react";
import { useCallback, useEffect, useMemo, useState } from "react";
import * as api from "@/api";
import { Button, DataTable, Dialog, DialogContent, DialogFooter, FilePicker, Input, Menu, MenuContent, MenuItem, MenuLabel, MenuTrigger, Page, PageEmpty, cn, confirmAction, toast, type Column } from "@/design";
import { bytes } from "@/format";
import { Mark } from "@/Mark";
import { go } from "@/route";

type Root = "home" | "shared";
const ROOT_LABEL: Record<Root, string> = { home: "My files", shared: "Shared" };
/** Where each place is in the editor; the editor keeps them in step with the volumes. */
const IN_EDITOR: Record<Root, string> = { home: "/home/workspace/Home", shared: "/home/workspace/Shared" };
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
  const call = api.openEditor(ws).finally(() => setTimeout(() => opening.delete(ws), 1500));
  opening.set(ws, call);
  return call;
}

const openKey = (ws: string) => `loamz.code.open.${ws}`;

/** Sends a folder (and maybe a file in it) to the Code screen, which opens it in a window of its own. */
function openInCode(ws: string, folder: string, file?: string) {
  remember(ws, folder);
  try {
    sessionStorage.setItem(openKey(ws), JSON.stringify({ folder, file }));
  } catch {
    /* storage blocked: the Code screen opens the last folder */
  }
  go({ screen: "code", ws });
}

/** Workspace: your files and the shared ones as folders you can walk through. "Open in Code" sends a folder or a file to the editor. */
export function Workspace({ ws }: { ws: string; me?: unknown }) {
  return (
    <div className="h-full overflow-auto">
      <Files ws={ws} onOpenInCode={(folder, file) => openInCode(ws, folder, file)} />
    </div>
  );
}

function Files({ ws, onOpenInCode }: { ws: string; onOpenInCode: (folder: string, file?: string) => void }) {
  const [places, setPlaces] = useState<api.CodePlaces | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [root, setRoot] = useState<Root | null>(null);
  const [path, setPath] = useState("");
  const [entries, setEntries] = useState<api.FileEntry[] | null>(null);
  const [filter, setFilter] = useState("");
  const [newFile, setNewFile] = useState<string | null>(null);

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
                <Icon className="shrink-0 text-muted" aria-hidden />
                <span className={`truncate font-medium ${row.folder ? "text-accent" : "text-foreground"}`}>{row.name}</span>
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
            return (
              <span className="inline-flex items-center gap-1" onClick={(e) => e.stopPropagation()}>
                <Button size="sm" variant="ghost" onClick={() => (row.folder ? onOpenInCode(inEditor(row.path)) : onOpenInCode(inEditor(path), row.name))} title={row.folder ? "Open this folder in the editor" : "Open this file in the editor"}>
                  <Code2 /> Open in Code
                </Button>
                <Button size="icon-sm" variant="ghost" aria-label={`Delete ${row.name}`} onClick={() => void remove(row)}>
                  <Trash2 />
                </Button>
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
    <div className="flex flex-col gap-3 p-6">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <ol className="flex flex-wrap items-center gap-1 text-sm">
          {crumbs.map((c, i) => (
            <li key={`${i}-${c.label}`} className="inline-flex items-center gap-1">
              {i > 0 && <ChevronRight className="text-muted" aria-hidden />}
              {c.onClick ? (
                <button type="button" className="cursor-pointer text-accent hover:underline" onClick={c.onClick}>{c.label}</button>
              ) : (
                <span className={i === crumbs.length - 1 ? "font-semibold text-foreground" : "text-muted"}>{c.label}</span>
              )}
            </li>
          ))}
        </ol>
        {root && (
          <div className="flex items-center gap-2">
            <Button variant="secondary" size="sm" onClick={() => onOpenInCode(inEditor(path))}>
              <FolderOpen /> Open this folder in Code
            </Button>
            <Button variant="secondary" size="sm" onClick={() => setNewFile("")}>
              <Plus /> New file
            </Button>
            <FilePicker variant="secondary" size="sm" onFiles={(f) => void upload(f)}>
              <Upload /> Upload
            </FilePicker>
            <Button variant="ghost" size="icon-sm" aria-label="Refresh" onClick={load}>
              <RefreshCw />
            </Button>
          </div>
        )}
      </div>
      {!places ? (
        <p className="flex items-center gap-2 text-sm text-muted"><Loader2 className="animate-spin" aria-hidden /> Loading…</p>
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
        <DataTable columns={columns} rows={[{ key: "home", root: "home" as Root }, { key: "shared", root: "shared" as Root }]} rowKey={(r) => r.key} onOpen={(r) => go((r as { root: Root }).root)} />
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
    </div>
  );
}

/** The folders a person may open in an editor window: everything, My files, Shared, and every folder in them (to three levels). */
function useFolders(ws: string): { value: string; label: string }[] {
  const [options, setOptions] = useState<{ value: string; label: string }[]>([
    { value: "/home/workspace", label: "Everything" },
    { value: IN_EDITOR.home, label: ROOT_LABEL.home },
    { value: IN_EDITOR.shared, label: ROOT_LABEL.shared },
  ]);
  useEffect(() => {
    let live = true;
    api.codePlaces(ws).then(async (places) => {
      const out = [{ value: "/home/workspace", label: "Everything" }];
      for (const root of ["home", "shared"] as Root[]) {
        out.push({ value: IN_EDITOR[root], label: ROOT_LABEL[root] });
        const dirs = new Set<string>();
        for (const f of await api.files(ws, places[root].id).catch(() => [] as api.FileEntry[])) {
          const parts = f.path.split("/").slice(0, -1);
          for (let i = 1; i <= Math.min(parts.length, 3); i++) dirs.add(parts.slice(0, i).join("/"));
        }
        for (const d of [...dirs].sort()) out.push({ value: `${IN_EDITOR[root]}/${d}`, label: `${ROOT_LABEL[root]} / ${d.split("/").join(" / ")}` });
      }
      if (live) setOptions(out);
    }, () => undefined);
    return () => {
      live = false;
    };
  }, [ws]);
  return options;
}

/** The person's own editor: opens or wakes it, and says how it is doing. One editor serves any number of windows. */
function useEditor(ws: string): { session: api.EditorSession | null; error: string | null; retry: () => void } {
  const [session, setSession] = useState<api.EditorSession | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [attempt, setAttempt] = useState(0);
  useEffect(() => {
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
          if (live) setError(e instanceof Error ? e.message : "The editor could not be opened.");
        },
      );
    };
    setSession(null);
    again();
    return () => {
      live = false;
      if (timer) clearTimeout(timer);
    };
  }, [ws, attempt]);
  return { session, error, retry: () => setAttempt((n) => n + 1) };
}

interface EditorWindow {
  id: string;
  folder: string;
  file?: string;
  minimized?: boolean;
}

const windowsKey = (ws: string) => `loamz.code.windows.${ws}`;
const nameOf = (folder: string) => (folder === "/home/workspace" ? "Everything" : folder.split("/").pop() || folder);
let counter = 0;
const newId = () => `w${Date.now().toString(36)}${counter++}`;

function loadWindows(ws: string): { windows: EditorWindow[]; active: string } {
  let windows: EditorWindow[] = [];
  try {
    windows = (JSON.parse(localStorage.getItem(windowsKey(ws)) ?? "[]") as EditorWindow[]).filter((w) => typeof w.folder === "string").map((w) => ({ ...w, file: undefined }));
  } catch {
    windows = [];
  }
  if (windows.length === 0) windows = [{ id: newId(), folder: remembered(ws) }];
  return { windows, active: windows.find((w) => !w.minimized)?.id ?? windows[0]?.id ?? "" };
}

/** Code: the person's own editor (VS Code in the browser) with the whole screen. A slim bar lists the editor windows: each is its own folder,
 * minimized or closed on its own, and + opens another. They all run in the one editor, which knows who the person is; see
 * docs/proposals/0010-workspace-and-git.md. */
export function Code({ ws }: { ws: string }) {
  const { session, error, retry } = useEditor(ws);
  const folders = useFolders(ws);
  const [state, setState] = useState(() => {
    const start = loadWindows(ws);
    // A folder or file sent from Workspace opens in a window of its own (or brings its window forward).
    let asked: { folder: string; file?: string } | null = null;
    try {
      const raw = sessionStorage.getItem(openKey(ws));
      if (raw) asked = JSON.parse(raw) as { folder: string; file?: string };
      sessionStorage.removeItem(openKey(ws));
    } catch {
      asked = null;
    }
    if (asked) {
      const found = start.windows.find((w) => w.folder === asked.folder);
      if (found) {
        found.minimized = false;
        found.file = asked.file;
        return { windows: start.windows, active: found.id };
      }
      const w: EditorWindow = { id: newId(), folder: asked.folder, file: asked.file };
      return { windows: [...start.windows, w], active: w.id };
    }
    return start;
  });
  useEffect(() => {
    try {
      localStorage.setItem(windowsKey(ws), JSON.stringify(state.windows.map(({ id, folder, minimized }) => ({ id, folder, minimized }))));
    } catch {
      /* storage blocked: windows are not remembered */
    }
  }, [ws, state.windows]);

  const open = (folder: string) => {
    const w: EditorWindow = { id: newId(), folder };
    remember(ws, folder);
    setState((s) => ({ windows: [...s.windows, w], active: w.id }));
  };
  const close = async (id: string) => {
    const ok = await confirmAction({ title: "Close this editor window?", description: "Unsaved changes in it are kept by the editor until you open the folder again.", confirmLabel: "Close" });
    if (!ok) return;
    setState((s) => {
      const windows = s.windows.filter((w) => w.id !== id);
      const active = s.active === id ? (windows.find((w) => !w.minimized)?.id ?? windows[0]?.id ?? "") : s.active;
      return { windows, active };
    });
  };
  const minimize = (id: string) =>
    setState((s) => {
      const windows = s.windows.map((w) => (w.id === id ? { ...w, minimized: true } : w));
      return { windows, active: s.active === id ? (windows.find((w) => !w.minimized)?.id ?? "") : s.active };
    });
  const show = (id: string) => setState((s) => ({ windows: s.windows.map((w) => (w.id === id ? { ...w, minimized: false } : w)), active: id }));

  const current = state.windows.find((w) => w.id === state.active && !w.minimized);
  return (
    <div className="flex h-full min-h-0 flex-col">
      <div className="relative min-h-0 flex-1">
        {session?.state === "running" && !error && (
          <div className="pointer-events-none absolute inset-x-0 top-0 z-10 flex h-9 items-center justify-between pl-[7.5rem] pr-1" role="tablist" aria-label="Editor windows">
            <span className="pointer-events-none absolute left-3.5 top-1/2 flex size-5 -translate-y-1/2 items-center justify-center rounded bg-background" aria-hidden>
              <Mark size={18} />
            </span>
            <div className="pointer-events-auto flex min-w-0 items-center gap-1">
              {state.windows.map((w) => (
                <button
                  key={w.id}
                  type="button"
                  role="tab"
                  aria-selected={w.id === state.active && !w.minimized}
                  onClick={() => show(w.id)}
                  title={w.folder}
                  className={cn(
                    "flex h-6 max-w-44 cursor-pointer items-center gap-1.5 rounded-md border px-2 text-xs",
                    w.id === state.active && !w.minimized ? "border-accent/50 bg-accent/15 font-medium text-foreground" : "border-transparent bg-black/10 text-muted hover:bg-black/20",
                  )}
                >
                  <FolderOpen className="size-3.5 shrink-0" aria-hidden />
                  <span className={cn("truncate", w.minimized && "italic")}>{nameOf(w.folder)}</span>
                </button>
              ))}
              <Menu>
                <MenuTrigger asChild>
                  <button type="button" aria-label="Open another editor window" title="Open a folder in a new window" className="flex size-6 cursor-pointer items-center justify-center rounded-md bg-black/10 text-muted hover:bg-black/20 hover:text-foreground">
                    <Plus className="size-4" />
                  </button>
                </MenuTrigger>
                <MenuContent align="start">
                  <MenuLabel>Open in a new window</MenuLabel>
                  {folders.map((f) => (
                    <MenuItem key={f.value} onSelect={() => open(f.value)}>
                      <FolderOpen /> {f.label}
                    </MenuItem>
                  ))}
                </MenuContent>
              </Menu>
            </div>
            {current && (
              <div className="pointer-events-auto mr-0.5 flex shrink-0 items-center overflow-hidden rounded-md border border-border bg-card shadow-sm">
                <button type="button" aria-label={`Minimize ${nameOf(current.folder)}`} title="Minimize this window" className="flex h-7 w-9 cursor-pointer items-center justify-center text-muted hover:bg-card-hover hover:text-foreground" onClick={() => minimize(current.id)}>
                  <Minus className="size-4" />
                </button>
                <button type="button" aria-label={`Close ${nameOf(current.folder)}`} title="Close this window" className="flex h-7 w-9 cursor-pointer items-center justify-center text-muted hover:bg-danger hover:text-white" onClick={() => void close(current.id)}>
                  <X className="size-4" />
                </button>
              </div>
            )}
          </div>
        )}
        {error || session?.state === "failed" ? (
          <Page title="Code">
            <PageEmpty icon={Code2} title="Your editor could not be started" action={<Button onClick={retry}>Try again</Button>}>
              {error ?? "The editor service did not start. Ask an administrator to check it."}
            </PageEmpty>
          </Page>
        ) : !session || session.state === "starting" ? (
          <div className="flex h-full items-center justify-center gap-2 text-sm text-muted">
            <Loader2 className="animate-spin" aria-hidden /> Starting your editor…
          </div>
        ) : (
          <>
            {state.windows.map((w) => (
              <iframe
                key={w.id}
                title={`Workspace editor for ${ws}: ${nameOf(w.folder)}`}
                src={`${session.url}?${editorQuery(w)}`}
                className={cn("absolute inset-0 h-full w-full border-0 bg-background", w.id !== state.active || w.minimized ? "hidden" : "")}
                allow="clipboard-read; clipboard-write; fullscreen"
              />
            ))}
            {!current && (
              <PageEmpty icon={Code2} title="No editor window is showing" action={<Button onClick={() => open(remembered(ws))}>Open a window</Button>}>
                Pick a minimized window above, or open a folder with +.
              </PageEmpty>
            )}
          </>
        )}
      </div>
    </div>
  );
}

function editorQuery(w: EditorWindow): string {
  const q = new URLSearchParams({ folder: w.folder });
  if (w.file) q.set("payload", JSON.stringify([["openFile", `vscode-remote://${location.host}${w.folder}/${w.file}`]]));
  return q.toString();
}

export default Workspace;

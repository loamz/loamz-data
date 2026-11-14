import {
  ChevronRight,
  Code2,
  Database,
  FilePlus,
  FileText,
  Folder,
  FolderOpen,
  FolderPlus,
  MoreHorizontal,
  Pencil,
  RefreshCw,
  Search,
  Trash2,
  Upload,
} from "lucide-react";
import { useEffect, useMemo, useRef, useState } from "react";
import * as api from "../api";
import {
  Button,
  Dialog,
  DialogContent,
  DialogFooter,
  FilePicker,
  Input,
  Menu,
  MenuContent,
  MenuItem,
  MenuTrigger,
  Select,
  cn,
  confirmAction,
  toast,
} from "../design";
import {
  buildFileTree,
  fileLanguage,
  joinPath,
  parentPath,
  type TreeNode,
} from "../workspaceTreeUtils";

export interface WorkspaceTreeProps {
  ws: string;
  selectedVolumeId?: string;
  selectedPath?: string;
  onSelectVolume?: (volId: string) => void;
  onSelectFile?: (file: { volumeId: string; path: string; size?: number }) => void;
  className?: string;
}

interface VolumeItem {
  id: string;
  name: string;
}

const rememberedKey = (ws: string) => `loamz.files.volume.${ws}`;

/** The volume to open first: the one used last, else the first that has anything in it, else the first. */
async function firstVolume(ws: string, list: { id: string }[]): Promise<string | undefined> {
  try {
    const last = localStorage.getItem(rememberedKey(ws));
    if (last && list.some((v) => v.id === last)) return last;
  } catch {
    /* storage blocked */
  }
  for (const v of list.slice(0, 8)) {
    try {
      if ((await api.files(ws, v.id)).length > 0) return v.id;
    } catch {
      /* not readable: try the next */
    }
  }
  return list[0]?.id;
}

export function WorkspaceTree({
  ws,
  selectedVolumeId: propVolumeId,
  selectedPath,
  onSelectVolume,
  onSelectFile,
  className,
}: WorkspaceTreeProps) {
  const [volumes, setVolumes] = useState<VolumeItem[]>([]);
  const [internalVolumeId, setInternalVolumeId] = useState("");
  const [loadingVolumes, setLoadingVolumes] = useState(false);

  const activeVolumeId = propVolumeId ?? internalVolumeId;

  const [files, setFiles] = useState<api.FileEntry[]>([]);
  const [loadingFiles, setLoadingFiles] = useState(false);
  const [fileError, setFileError] = useState<string | null>(null);

  const [openFolders, setOpenFolders] = useState<Set<string>>(new Set());
  const [createdFolders, setCreatedFolders] = useState<Set<string>>(new Set());
  const [filterText, setFilterText] = useState("");

  // Dialog states
  const [newFileDialogOpen, setNewFileDialogOpen] = useState(false);
  const [newFilePath, setNewFilePath] = useState("");
  const [newFileTargetFolder, setNewFileTargetFolder] = useState("");

  const [newFolderDialogOpen, setNewFolderDialogOpen] = useState(false);
  const [newFolderPath, setNewFolderPath] = useState("");
  const [newFolderTargetFolder, setNewFolderTargetFolder] = useState("");

  const [renameDialogOpen, setRenameDialogOpen] = useState(false);
  const [renameNode, setRenameNode] = useState<TreeNode | null>(null);
  const [renameNewPath, setRenameNewPath] = useState("");

  const [uploadTargetFolder, setUploadTargetFolder] = useState("");
  const folderUploadInputRef = useRef<HTMLInputElement>(null);

  // Load volumes
  useEffect(() => {
    let live = true;
    setLoadingVolumes(true);

    async function fetchVolumes() {
      try {
        const hits = await api.search(ws, { kind: "volume" });
        if (!live) return;
        if (hits.length > 0) {
          const list = hits.map((h) => ({ id: h.id, name: h.path || h.name }));
          setVolumes(list);
          if (!propVolumeId && list[0]) {
            const first = (await firstVolume(ws, list)) ?? list[0].id;
            if (!live) return;
            setInternalVolumeId(first);
            onSelectVolume?.(first);
          }
          return;
        }
      } catch {
        // Fall back to catalog traversal
      }

      try {
        const catalogs = await api.list(ws, "");
        if (!live) return;
        const list: VolumeItem[] = [];
        for (const cat of catalogs) {
          const schemas = await api.list(ws, cat.id);
          if (!live) return;
          for (const sc of schemas) {
            const children = await api.list(ws, sc.id);
            if (!live) return;
            for (const ch of children) {
              if (ch.kind === "volume") {
                list.push({ id: ch.id, name: `${cat.name}.${sc.name}.${ch.name}` });
              }
            }
          }
        }
        if (live) {
          setVolumes(list);
          if (!propVolumeId && list[0]) {
            const first = (await firstVolume(ws, list)) ?? list[0].id;
            if (!live) return;
            setInternalVolumeId(first);
            onSelectVolume?.(first);
          }
        }
      } catch (err) {
        if (live) toast.error("Could not load volumes", (err as Error).message);
      } finally {
        if (live) setLoadingVolumes(false);
      }
    }

    void fetchVolumes();
    return () => {
      live = false;
    };
  }, [ws, propVolumeId, onSelectVolume]);

  // Load files for active volume
  const loadFiles = async (volId: string) => {
    if (!volId) {
      setFiles([]);
      return;
    }
    setLoadingFiles(true);
    setFileError(null);
    try {
      const items = await api.files(ws, volId);
      setFiles(items);
    } catch (err) {
      setFileError((err as Error).message);
      toast.error("Could not load files", (err as Error).message);
    } finally {
      setLoadingFiles(false);
    }
  };

  useEffect(() => {
    if (activeVolumeId) {
      void loadFiles(activeVolumeId);
    } else {
      setFiles([]);
    }
  }, [ws, activeVolumeId]);

  const expandAncestors = (path: string) => {
    const parents: string[] = [];
    let cur = parentPath(path);
    while (cur) {
      parents.push(cur);
      cur = parentPath(cur);
    }
    if (parents.length === 0) return;
    setOpenFolders((prev) => {
      const next = new Set(prev);
      parents.forEach((p) => next.add(p));
      return next;
    });
  };

  // Expand parent folders of selectedPath when selectedPath changes
  useEffect(() => {
    if (selectedPath) {
      expandAncestors(selectedPath);
    }
  }, [selectedPath]);

  // Build tree from files and locally created empty folders
  const treeNodes = useMemo(() => {
    const combined: api.FileEntry[] = [...files];
    for (const folder of createdFolders) {
      combined.push({ path: `${folder}/`, size: 0 });
    }

    const filtered = filterText.trim()
      ? combined.filter((f) => f.path.toLowerCase().includes(filterText.toLowerCase()))
      : combined;

    return buildFileTree(filtered);
  }, [files, createdFolders, filterText]);

  const toggleFolder = (path: string) => {
    setOpenFolders((prev) => {
      const next = new Set(prev);
      if (next.has(path)) {
        next.delete(path);
      } else {
        next.add(path);
      }
      return next;
    });
  };

  // Actions
  const handleCreateFile = async () => {
    if (!activeVolumeId) {
      toast.error("Please select a volume first");
      return;
    }
    const clean = newFilePath.trim().replace(/^\/+|\/+$/g, "");
    if (!clean) {
      toast.error("File name cannot be empty");
      return;
    }
    const targetPath = joinPath(newFileTargetFolder, clean);
    try {
      await api.upload(ws, activeVolumeId, targetPath, new Blob(["\n"]));
      toast.success(`Created ${targetPath}`);
      setNewFileDialogOpen(false);
      setNewFilePath("");
      setNewFileTargetFolder("");
      expandAncestors(targetPath);
      await loadFiles(activeVolumeId);
      onSelectFile?.({ volumeId: activeVolumeId, path: targetPath, size: 1 });
    } catch (err) {
      toast.error("Could not create file", (err as Error).message);
    }
  };

  const handleCreateFolder = async () => {
    if (!activeVolumeId) {
      toast.error("Please select a volume first");
      return;
    }
    const clean = newFolderPath.trim().replace(/^\/+|\/+$/g, "");
    if (!clean) {
      toast.error("Folder path cannot be empty");
      return;
    }
    const targetPath = joinPath(newFolderTargetFolder, clean);
    try {
      // Upload .gitkeep marker to persist directory prefix
      await api.upload(ws, activeVolumeId, `${targetPath}/.gitkeep`, new Blob([""]));
      setCreatedFolders((prev) => new Set(prev).add(targetPath));
      setOpenFolders((prev) => new Set(prev).add(targetPath));
      expandAncestors(targetPath);
      toast.success(`Created folder ${targetPath}`);
      setNewFolderDialogOpen(false);
      setNewFolderPath("");
      setNewFolderTargetFolder("");
      await loadFiles(activeVolumeId);
    } catch (err) {
      toast.error("Could not create folder", (err as Error).message);
    }
  };

  const handleUploadFiles = async (fileList: File[], targetFolder = "") => {
    if (!activeVolumeId) {
      toast.error("Please select a volume first");
      return;
    }
    if (fileList.length === 0) return;

    let lastUploadedPath = "";
    for (const f of fileList) {
      const fullPath = joinPath(targetFolder, f.name);
      try {
        await api.upload(ws, activeVolumeId, fullPath, f);
        toast.success(`Uploaded ${f.name}`);
        lastUploadedPath = fullPath;
        expandAncestors(fullPath);
      } catch (err) {
        toast.error(`Could not upload ${f.name}`, (err as Error).message);
      }
    }
    await loadFiles(activeVolumeId);
    if (fileList.length === 1 && lastUploadedPath) {
      onSelectFile?.({ volumeId: activeVolumeId, path: lastUploadedPath });
    }
  };

  const handleRename = async () => {
    if (!activeVolumeId || !renameNode) return;
    const oldPath = renameNode.path;
    const newPath = renameNewPath.trim().replace(/^\/+|\/+$/g, "");
    if (!newPath || newPath === oldPath) {
      setRenameDialogOpen(false);
      return;
    }

    try {
      if (renameNode.isDir) {
        // Find all files inside old directory prefix
        const prefix = `${oldPath}/`;
        const matchingFiles = files.filter((f) => f.path.startsWith(prefix));
        for (const file of matchingFiles) {
          const sub = file.path.slice(prefix.length);
          const target = joinPath(newPath, sub);
          const blob = await api.download(ws, activeVolumeId, file.path);
          await api.upload(ws, activeVolumeId, target, blob);
          await api.removeFile(ws, activeVolumeId, file.path);
        }
        setCreatedFolders((prev) => {
          const next = new Set(prev);
          next.delete(oldPath);
          next.add(newPath);
          return next;
        });
        toast.success(`Renamed to ${newPath}`);
      } else {
        const blob = await api.download(ws, activeVolumeId, oldPath);
        await api.upload(ws, activeVolumeId, newPath, blob);
        await api.removeFile(ws, activeVolumeId, oldPath);
        toast.success(`Renamed to ${newPath}`);
        if (selectedPath === oldPath) {
          onSelectFile?.({ volumeId: activeVolumeId, path: newPath });
        }
      }
      setRenameDialogOpen(false);
      setRenameNode(null);
      setRenameNewPath("");
      await loadFiles(activeVolumeId);
    } catch (err) {
      toast.error("Could not rename", (err as Error).message);
    }
  };

  const handleDelete = async (node: TreeNode) => {
    if (!activeVolumeId) return;
    const confirmed = await confirmAction({
      title: `Delete ${node.name}?`,
      description: node.isDir
        ? `This will permanently delete all files in "${node.path}".`
        : `This will permanently delete "${node.path}".`,
      confirmLabel: "Delete",
      danger: true,
    });
    if (!confirmed) return;

    try {
      if (node.isDir) {
        const prefix = `${node.path}/`;
        const toDelete = files.filter((f) => f.path.startsWith(prefix) || f.path === node.path);
        for (const f of toDelete) {
          await api.removeFile(ws, activeVolumeId, f.path);
        }
        setCreatedFolders((prev) => {
          const next = new Set(prev);
          next.delete(node.path);
          return next;
        });
        toast.success(`Deleted folder ${node.name}`);
      } else {
        await api.removeFile(ws, activeVolumeId, node.path);
        toast.success(`Deleted ${node.name}`);
        if (selectedPath === node.path) {
          onSelectFile?.({ volumeId: activeVolumeId, path: "" });
        }
      }
      await loadFiles(activeVolumeId);
    } catch (err) {
      toast.error("Could not delete", (err as Error).message);
    }
  };

  const volumeOptions = volumes.map((v) => ({
    value: v.id,
    label: v.name,
  }));

  return (
    <div className={cn("flex h-full w-full flex-col bg-card text-foreground", className)}>
      {/* Hidden file input for uploading directly into a folder */}
      <input
        ref={folderUploadInputRef}
        type="file"
        hidden
        multiple
        onChange={(e) => {
          const chosen = Array.from(e.target.files ?? []);
          e.target.value = "";
          if (chosen.length > 0) {
            void handleUploadFiles(chosen, uploadTargetFolder);
          }
        }}
      />

      {/* Header with Volume Picker */}
      <div className="flex flex-col gap-2 border-b border-border p-2.5">
        <div className="flex items-center justify-between gap-1">
          <span className="text-xs font-semibold uppercase tracking-wider text-muted">
            Workspace
          </span>
          <Button
            variant="ghost"
            size="icon-sm"
            aria-label="Refresh files"
            title="Refresh files"
            disabled={loadingFiles || !activeVolumeId}
            onClick={() => void loadFiles(activeVolumeId)}
          >
            <RefreshCw className={cn("size-3.5", loadingFiles && "animate-spin")} />
          </Button>
        </div>

        <Select
          aria-label="Select Volume"
          value={activeVolumeId}
          onValueChange={(val) => {
            try {
              localStorage.setItem(rememberedKey(ws), val);
            } catch {
              /* storage blocked */
            }
            setInternalVolumeId(val);
            onSelectVolume?.(val);
          }}
          options={volumeOptions}
          placeholder={loadingVolumes ? "Loading volumes…" : "Select a volume…"}
          disabled={loadingVolumes || volumeOptions.length === 0}
        />

        {/* Action bar */}
        <div className="flex items-center gap-1 pt-0.5">
          <Button
            variant="ghost"
            size="sm"
            className="h-control-sm flex-1 gap-1 px-2 text-xs"
            disabled={!activeVolumeId}
            onClick={() => {
              setNewFileTargetFolder("");
              setNewFilePath("");
              setNewFileDialogOpen(true);
            }}
          >
            <FilePlus className="size-3.5" />
            <span>New file</span>
          </Button>

          <Button
            variant="ghost"
            size="sm"
            className="h-control-sm flex-1 gap-1 px-2 text-xs"
            disabled={!activeVolumeId}
            onClick={() => {
              setNewFolderTargetFolder("");
              setNewFolderPath("");
              setNewFolderDialogOpen(true);
            }}
          >
            <FolderPlus className="size-3.5" />
            <span>New folder</span>
          </Button>

          <FilePicker
            variant="ghost"
            size="sm"
            className="h-control-sm px-2 text-xs"
            disabled={!activeVolumeId}
            onFiles={(f) => void handleUploadFiles(f, "")}
            aria-label="Upload file"
            title="Upload file"
          >
            <Upload className="size-3.5" />
          </FilePicker>
        </div>

        {/* Filter input */}
        <div className="relative">
          <Search className="pointer-events-none absolute left-2 top-1/2 size-3 -translate-y-1/2 text-muted" />
          <Input
            size="sm"
            placeholder="Filter files…"
            aria-label="Filter files"
            value={filterText}
            onChange={(e) => setFilterText(e.target.value)}
            className="h-control-sm pl-7 text-xs"
          />
        </div>
      </div>

      {/* Tree Content */}
      <div
        className="scroll-area min-h-0 flex-1 overflow-y-auto p-1.5"
        onDragOver={(e) => {
          e.preventDefault();
        }}
        onDrop={(e) => {
          e.preventDefault();
          if (activeVolumeId && e.dataTransfer.files.length > 0) {
            void handleUploadFiles(Array.from(e.dataTransfer.files), uploadTargetFolder);
          }
        }}
      >
        {loadingFiles && files.length === 0 ? (
          <div className="flex h-32 items-center justify-center text-xs text-muted">
            Loading files…
          </div>
        ) : fileError ? (
          <div className="p-3 text-center text-xs text-danger">
            {fileError}
            <div className="mt-2">
              <Button size="sm" variant="secondary" onClick={() => void loadFiles(activeVolumeId)}>
                Retry
              </Button>
            </div>
          </div>
        ) : !activeVolumeId ? (
          <div className="p-4 text-center text-xs text-muted">
            Select a volume to view and edit files.
          </div>
        ) : treeNodes.length === 0 ? (
          <div className="flex flex-col items-center justify-center p-6 text-center text-xs text-muted">
            <p>No files in this volume yet.</p>
            <div className="mt-3 flex gap-2">
              <Button
                size="sm"
                variant="secondary"
                onClick={() => {
                  setNewFileTargetFolder("");
                  setNewFilePath("");
                  setNewFileDialogOpen(true);
                }}
              >
                <FilePlus className="size-3.5 mr-1" /> New file
              </Button>
            </div>
          </div>
        ) : (
          <ul role="tree" className="flex flex-col gap-0.5">
            {treeNodes.map((node) => (
              <FileTreeNode
                key={node.path}
                node={node}
                depth={0}
                selectedPath={selectedPath}
                openFolders={openFolders}
                onToggleFolder={toggleFolder}
                onSelectFile={(path, size) =>
                  onSelectFile?.({ volumeId: activeVolumeId, path, size })
                }
                onNewFileInFolder={(folder) => {
                  setNewFileTargetFolder(folder);
                  setNewFilePath("");
                  setNewFileDialogOpen(true);
                }}
                onNewSubfolder={(folder) => {
                  setNewFolderTargetFolder(folder);
                  setNewFolderPath("");
                  setNewFolderDialogOpen(true);
                }}
                onUploadInFolder={(folder) => {
                  setUploadTargetFolder(folder);
                  folderUploadInputRef.current?.click();
                }}
                onRename={(n) => {
                  setRenameNode(n);
                  setRenameNewPath(n.path);
                  setRenameDialogOpen(true);
                }}
                onDelete={(n) => void handleDelete(n)}
              />
            ))}
          </ul>
        )}
      </div>

      {/* New File Dialog */}
      <Dialog open={newFileDialogOpen} onOpenChange={setNewFileDialogOpen}>
        <DialogContent
          title="New file"
          description={
            newFileTargetFolder
              ? `Create a file inside ${newFileTargetFolder}`
              : "Create a new file in volume"
          }
        >
          <form
            onSubmit={(e) => {
              e.preventDefault();
              void handleCreateFile();
            }}
            className="space-y-4"
          >
            <div className="space-y-1.5">
              <label className="text-xs font-medium text-foreground">File name</label>
              <Input
                placeholder="e.g. script.py, query.sql"
                value={newFilePath}
                onChange={(e) => setNewFilePath(e.target.value)}
                autoFocus
              />
              {newFileTargetFolder && (
                <p className="text-xs text-muted">
                  Path: <code className="text-foreground">{joinPath(newFileTargetFolder, newFilePath)}</code>
                </p>
              )}
            </div>
            <DialogFooter>
              <Button type="button" variant="ghost" onClick={() => setNewFileDialogOpen(false)}>
                Cancel
              </Button>
              <Button type="submit" variant="primary" disabled={!newFilePath.trim()}>
                Create
              </Button>
            </DialogFooter>
          </form>
        </DialogContent>
      </Dialog>

      {/* New Folder Dialog */}
      <Dialog open={newFolderDialogOpen} onOpenChange={setNewFolderDialogOpen}>
        <DialogContent
          title="New folder"
          description={
            newFolderTargetFolder
              ? `Create a folder inside ${newFolderTargetFolder}`
              : "Create a new folder path prefix"
          }
        >
          <form
            onSubmit={(e) => {
              e.preventDefault();
              void handleCreateFolder();
            }}
            className="space-y-4"
          >
            <div className="space-y-1.5">
              <label className="text-xs font-medium text-foreground">Folder name</label>
              <Input
                placeholder="e.g. models, data/raw"
                value={newFolderPath}
                onChange={(e) => setNewFolderPath(e.target.value)}
                autoFocus
              />
              {newFolderTargetFolder && (
                <p className="text-xs text-muted">
                  Path: <code className="text-foreground">{joinPath(newFolderTargetFolder, newFolderPath)}</code>
                </p>
              )}
            </div>
            <DialogFooter>
              <Button type="button" variant="ghost" onClick={() => setNewFolderDialogOpen(false)}>
                Cancel
              </Button>
              <Button type="submit" variant="primary" disabled={!newFolderPath.trim()}>
                Create
              </Button>
            </DialogFooter>
          </form>
        </DialogContent>
      </Dialog>

      {/* Rename Dialog */}
      <Dialog open={renameDialogOpen} onOpenChange={setRenameDialogOpen}>
        <DialogContent
          title={`Rename ${renameNode?.isDir ? "folder" : "file"}`}
          description={`Rename "${renameNode?.path}"`}
        >
          <form
            onSubmit={(e) => {
              e.preventDefault();
              void handleRename();
            }}
            className="space-y-4"
          >
            <div className="space-y-1.5">
              <label className="text-xs font-medium text-foreground">New path</label>
              <Input
                value={renameNewPath}
                onChange={(e) => setRenameNewPath(e.target.value)}
                autoFocus
              />
            </div>
            <DialogFooter>
              <Button type="button" variant="ghost" onClick={() => setRenameDialogOpen(false)}>
                Cancel
              </Button>
              <Button
                type="submit"
                variant="primary"
                disabled={!renameNewPath.trim() || renameNewPath.trim() === renameNode?.path}
              >
                Rename
              </Button>
            </DialogFooter>
          </form>
        </DialogContent>
      </Dialog>
    </div>
  );
}

interface FileTreeNodeProps {
  node: TreeNode;
  depth: number;
  selectedPath?: string;
  openFolders: Set<string>;
  onToggleFolder: (path: string) => void;
  onSelectFile: (path: string, size?: number) => void;
  onNewFileInFolder: (folder: string) => void;
  onNewSubfolder: (folder: string) => void;
  onUploadInFolder: (folder: string) => void;
  onRename: (node: TreeNode) => void;
  onDelete: (node: TreeNode) => void;
}

function FileTreeNode({
  node,
  depth,
  selectedPath,
  openFolders,
  onToggleFolder,
  onSelectFile,
  onNewFileInFolder,
  onNewSubfolder,
  onUploadInFolder,
  onRename,
  onDelete,
}: FileTreeNodeProps) {
  const isOpen = openFolders.has(node.path);
  const isSelected = !node.isDir && selectedPath === node.path;
  const lang = !node.isDir ? fileLanguage(node.path) : "text";

  // Hide internal placeholder file (.gitkeep) if it is shown as leaf
  if (!node.isDir && (node.name === ".gitkeep" || node.name === ".keep")) {
    return null;
  }

  return (
    <li role="treeitem" aria-expanded={node.isDir ? isOpen : undefined} aria-selected={isSelected}>
      <div
        className={cn(
          "group flex h-control-sm items-center rounded-md pr-1 text-xs text-foreground transition-colors select-none",
          isSelected ? "bg-accent/15 text-accent font-medium" : "hover:bg-card-hover"
        )}
        style={{ paddingLeft: `${2 + depth * 12}px` }}
      >
        {node.isDir ? (
          <button
            type="button"
            aria-label={isOpen ? `Collapse ${node.name}` : `Expand ${node.name}`}
            onClick={() => onToggleFolder(node.path)}
            className="flex size-4 shrink-0 cursor-pointer items-center justify-center rounded text-muted hover:text-foreground"
          >
            <ChevronRight
              className={cn("size-3 transition-transform", isOpen && "rotate-90")}
              aria-hidden
            />
          </button>
        ) : (
          <span className="size-4 shrink-0" aria-hidden />
        )}

        <button
          type="button"
          onClick={() => {
            if (node.isDir) {
              onToggleFolder(node.path);
            } else {
              onSelectFile(node.path, node.size);
            }
          }}
          title={node.path}
          className="flex h-full min-w-0 flex-1 cursor-pointer items-center gap-1.5 text-left focus-visible:outline-2 focus-visible:outline-offset-[-2px] focus-visible:outline-accent"
        >
          {node.isDir ? (
            isOpen ? (
              <FolderOpen className="size-3.5 shrink-0 text-muted" aria-hidden />
            ) : (
              <Folder className="size-3.5 shrink-0 text-muted" aria-hidden />
            )
          ) : lang === "python" ? (
            <Code2
              className={cn("size-3.5 shrink-0", isSelected ? "text-accent" : "text-blue-500")}
              aria-hidden
            />
          ) : lang === "sql" ? (
            <Database
              className={cn("size-3.5 shrink-0", isSelected ? "text-accent" : "text-amber-500")}
              aria-hidden
            />
          ) : (
            <FileText
              className={cn("size-3.5 shrink-0", isSelected ? "text-accent" : "text-muted")}
              aria-hidden
            />
          )}
          <span className="truncate">{node.name}</span>
        </button>

        {/* Item context menu */}
        <Menu>
          <MenuTrigger asChild>
            <Button
              variant="ghost"
              size="icon-sm"
              className="size-5 shrink-0 opacity-0 group-hover:opacity-100 group-focus-within:opacity-100"
              aria-label={`Actions for ${node.name}`}
            >
              <MoreHorizontal className="size-3.5 text-muted" />
            </Button>
          </MenuTrigger>
          <MenuContent align="end">
            {node.isDir && (
              <>
                <MenuItem onClick={() => onNewFileInFolder(node.path)}>
                  <FilePlus className="size-3.5" /> New file here
                </MenuItem>
                <MenuItem onClick={() => onNewSubfolder(node.path)}>
                  <FolderPlus className="size-3.5" /> New folder here
                </MenuItem>
                <MenuItem onClick={() => onUploadInFolder(node.path)}>
                  <Upload className="size-3.5 text-muted" /> Upload files here
                </MenuItem>
              </>
            )}
            <MenuItem onClick={() => onRename(node)}>
              <Pencil className="size-3.5" /> Rename
            </MenuItem>
            <MenuItem tone="danger" onClick={() => onDelete(node)}>
              <Trash2 className="size-3.5 text-danger" /> Delete
            </MenuItem>
          </MenuContent>
        </Menu>
      </div>

      {node.isDir && isOpen && node.children && (
        <ul role="group" className="flex flex-col gap-0.5">
          {node.children.map((child) => (
            <FileTreeNode
              key={child.path}
              node={child}
              depth={depth + 1}
              selectedPath={selectedPath}
              openFolders={openFolders}
              onToggleFolder={onToggleFolder}
              onSelectFile={onSelectFile}
              onNewFileInFolder={onNewFileInFolder}
              onNewSubfolder={onNewSubfolder}
              onUploadInFolder={onUploadInFolder}
              onRename={onRename}
              onDelete={onDelete}
            />
          ))}
        </ul>
      )}
    </li>
  );
}

import type { FileEntry } from "./api";

export interface TreeNode {
  name: string;
  path: string;
  isDir: boolean;
  size?: number;
  children?: TreeNode[];
}

/**
 * Join directory prefix and filename/path into a normalized path without leading or trailing slashes.
 */
export function joinPath(prefix: string, name: string): string {
  const p = prefix.trim().replace(/^\/+|\/+$/g, "");
  const n = name.trim().replace(/^\/+|\/+$/g, "");
  if (!p) return n;
  if (!n) return p;
  return `${p}/${n}`;
}

/**
 * Return parent directory path, or "" if the path has no parent directory.
 */
export function parentPath(path: string): string {
  const trimmed = path.trim().replace(/^\/+|\/+$/g, "");
  const idx = trimmed.lastIndexOf("/");
  if (idx === -1) return "";
  return trimmed.slice(0, idx);
}

/**
 * Check if a file is executable code (.py or .sql).
 */
export function isCodeFile(path: string): boolean {
  const lower = path.toLowerCase();
  return lower.endsWith(".py") || lower.endsWith(".sql");
}

/**
 * Determine the language type based on file extension.
 */
export function fileLanguage(path: string): "python" | "sql" | "text" {
  const lower = path.toLowerCase();
  if (lower.endsWith(".py")) return "python";
  if (lower.endsWith(".sql")) return "sql";
  return "text";
}

/**
 * Pure function to build a tree hierarchy from flat FileEntry list.
 * Folders are sorted before files, and both are sorted alphabetically.
 * If openFolders is provided, closed directories have children: undefined.
 */
export function buildFileTree(files: FileEntry[], openFolders?: Set<string>): TreeNode[] {
  interface IntermediateDir {
    name: string;
    path: string;
    subdirs: Map<string, IntermediateDir>;
    files: Map<string, TreeNode>;
  }

  const root: IntermediateDir = {
    name: "",
    path: "",
    subdirs: new Map(),
    files: new Map(),
  };

  for (const entry of files) {
    if (!entry || !entry.path) continue;
    const cleanPath = entry.path.replace(/^\/+/, "");
    if (!cleanPath) continue;

    const isExplicitDir = cleanPath.endsWith("/");
    const normalized = cleanPath.replace(/\/+$/, "");
    const parts = normalized.split("/").filter(Boolean);
    if (parts.length === 0) continue;

    let current = root;
    let currentPath = "";

    const dirPartsCount = isExplicitDir ? parts.length : parts.length - 1;

    for (let i = 0; i < dirPartsCount; i++) {
      const part = parts[i];
      currentPath = currentPath ? `${currentPath}/${part}` : part;
      let next = current.subdirs.get(part);
      if (!next) {
        next = {
          name: part,
          path: currentPath,
          subdirs: new Map(),
          files: new Map(),
        };
        current.subdirs.set(part, next);
      }
      current = next;
    }

    if (!isExplicitDir) {
      const fileName = parts[parts.length - 1];
      const filePath = normalized;
      current.files.set(fileName, {
        name: fileName,
        path: filePath,
        isDir: false,
        size: entry.size,
      });
    }
  }

  function convert(dir: IntermediateDir): TreeNode[] {
    const dirNodes: TreeNode[] = [];
    for (const sub of dir.subdirs.values()) {
      const isOpen = openFolders === undefined || openFolders.has(sub.path);
      dirNodes.push({
        name: sub.name,
        path: sub.path,
        isDir: true,
        children: isOpen ? convert(sub) : undefined,
      });
    }
    dirNodes.sort((a, b) => a.name.localeCompare(b.name));

    const fileNodes = Array.from(dir.files.values());
    fileNodes.sort((a, b) => a.name.localeCompare(b.name));

    return [...dirNodes, ...fileNodes];
  }

  return convert(root);
}

export type Theme = "system" | "light" | "dark";
const KEY = "loamz-data-theme";

export function getTheme(): Theme {
  try {
    const t = localStorage.getItem(KEY);
    return t === "light" || t === "dark" ? t : "system";
  } catch {
    return "system";
  }
}

export function applyTheme(t: Theme): void {
  const dark = t === "dark" || (t === "system" && matchMedia("(prefers-color-scheme: dark)").matches);
  document.documentElement.classList.toggle("dark", dark);
}

export function setTheme(t: Theme): void {
  try {
    if (t === "system") localStorage.removeItem(KEY);
    else localStorage.setItem(KEY, t);
  } catch {
    /* private mode: the choice lasts until the page closes */
  }
  applyTheme(t);
}

const FRAME_TOKEN_MAP: readonly [string, string][] = [
  ["--background", "--loamz-background"],
  ["--surface", "--loamz-surface"],
  ["--card", "--loamz-card"],
  ["--card-hover", "--loamz-card-hover"],
  ["--shell-side", "--loamz-side"],
  ["--shell-side2", "--loamz-side2"],
  ["--border", "--loamz-border"],
  ["--foreground", "--loamz-text"],
  ["--muted", "--loamz-muted"],
  ["--accent", "--loamz-accent"],
  ["--accent-2", "--loamz-accent-2"],
];

/** Reads the active console design tokens from `:root` so framed tools follow the exact theme without duplicating hex values. */
export function readFrameTokens(): Record<string, string> {
  const cs = getComputedStyle(document.documentElement);
  const out: Record<string, string> = {};
  for (const [src, dst] of FRAME_TOKEN_MAP) {
    const val = cs.getPropertyValue(src).trim();
    if (val) out[dst] = val;
  }
  return out;
}

export function postFrameTokens(frame: HTMLIFrameElement | null, toolName: string, origin: string): void {
  frame?.contentWindow?.postMessage({ loamz: `${toolName}-tokens`, tokens: readFrameTokens() }, origin);
}

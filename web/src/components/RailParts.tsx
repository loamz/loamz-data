import { Building2, Check, ChevronsUpDown, Laptop, LogOut, Moon, Sun } from "lucide-react";
import { useEffect, useState, type AnchorHTMLAttributes, type ReactNode } from "react";
import { Button, Menu, MenuContent, MenuItem, MenuLabel, MenuSeparator, MenuSub, MenuSubContent, MenuSubTrigger, MenuTrigger, Tooltip, cn, useSidebarCollapsed } from "@/design";
import type { Me, WorkspaceInfo } from "@/api";
import { signOut } from "@/auth";
import { go, hrefOf, type Route } from "@/route";
import { openWorkspace } from "@/site";
import { applyTheme, getTheme, setTheme } from "@/theme";

/** A link that moves without reloading the page, and still opens in a new tab when asked to. */
export function Link({ to, children, ...rest }: { to: Route; children: ReactNode } & AnchorHTMLAttributes<HTMLAnchorElement>) {
  return (
    <a
      href={hrefOf(to)}
      onClick={(e) => {
        if (e.metaKey || e.ctrlKey || e.shiftKey || e.button !== 0) return;
        e.preventDefault();
        go(to);
      }}
      {...rest}
    >
      {children}
    </a>
  );
}

export function ThemeButton() {
  const [theme, setThemeState] = useState(getTheme);
  const dark = theme === "dark" || (theme === "system" && matchMedia("(prefers-color-scheme: dark)").matches);
  useEffect(() => applyTheme(theme), [theme]);
  return (
    <Tooltip label={dark ? "Light theme" : "Dark theme"} side="bottom">
      <Button
        variant="ghost"
        size="icon"
        aria-label={dark ? "Switch to light theme" : "Switch to dark theme"}
        onClick={() => {
          const next = dark ? "light" : "dark";
          setTheme(next);
          setThemeState(next);
        }}
      >
        {dark ? <Sun /> : <Moon />}
      </Button>
    </Tooltip>
  );
}

/** The person's menu: who they are, workspace switching, theme, whatever `children` adds, and signing out. */
export function UserMenu({
  me,
  note,
  children,
  currentWs,
  allWs,
  sidebar,
}: {
  me: Me | undefined;
  note?: string;
  children?: ReactNode;
  currentWs?: string;
  allWs?: WorkspaceInfo[];
  sidebar?: boolean;
}) {
  const [theme, setThemeState] = useState(getTheme);
  const dark = theme === "dark" || (theme === "system" && matchMedia("(prefers-color-scheme: dark)").matches);
  useEffect(() => applyTheme(theme), [theme]);
  const collapsed = useSidebarCollapsed();

  const changeTheme = (t: "system" | "light" | "dark") => {
    setTheme(t);
    setThemeState(t);
  };

  const currentWorkspace = allWs?.find((w) => w.id === currentWs);
  const orgs = allWs ? [...new Set(allWs.map((w) => w.org_alias))] : [];

  return (
    <Menu>
      <MenuTrigger asChild>
        {sidebar ? (
          <button
            type="button"
            aria-label="Account menu"
            title={collapsed ? (me?.name || me?.subject || "Account") : undefined}
            className={cn(
              "flex h-control-md w-full cursor-pointer items-center gap-2.5 rounded-md text-left text-sm font-medium text-foreground transition-colors " +
                "hover:bg-card-hover focus-visible:outline-2 focus-visible:outline-accent",
              collapsed ? "justify-center px-0" : "px-2.5",
            )}
          >
            <span className="flex size-6 shrink-0 items-center justify-center rounded-full bg-badge text-2xs font-semibold uppercase text-badge-foreground">
              {(me?.name || me?.subject || "?").slice(0, 2)}
            </span>
            {!collapsed && (
              <>
                <span className="min-w-0 flex-1 truncate">{me?.name || me?.subject || "Account"}</span>
                <ChevronsUpDown className="size-3.5 shrink-0 text-muted" aria-hidden />
              </>
            )}
          </button>
        ) : (
          <Button variant="ghost" size="icon" aria-label="Account menu" className="rounded-full bg-badge text-xs font-semibold uppercase text-badge-foreground">
            {(me?.name || me?.subject || "?").slice(0, 2)}
          </Button>
        )}
      </MenuTrigger>
      <MenuContent
        side={sidebar ? "top" : "bottom"}
        align={sidebar ? "start" : "end"}
        sideOffset={sidebar ? 8 : 6}
        collisionPadding={8}
        className={sidebar ? (collapsed ? "w-44" : "w-[var(--radix-dropdown-menu-trigger-width)] min-w-0") : "min-w-44"}
      >
        <div className="px-2.5 py-1.5">
          <p className="truncate text-xs font-semibold text-foreground">{me?.name || me?.subject || "Account"}</p>
          {me?.email && <p className="truncate text-2xs text-muted">{me.email}</p>}
        </div>
        {note && <p className="px-2.5 pb-1 text-2xs text-muted">{note}</p>}
        <MenuSeparator />
        {allWs && allWs.length > 0 && (
          <MenuSub>
            <MenuSubTrigger value={currentWorkspace?.name}>
              <span className="flex items-center gap-2">
                <Building2 className="size-4 text-muted" />
                <span>Workspace</span>
              </span>
            </MenuSubTrigger>
            <MenuSubContent sideOffset={8}>
              {orgs.map((org, i) => (
                <div key={org}>
                  {i > 0 && <MenuSeparator />}
                  <MenuLabel>{org}</MenuLabel>
                  {allWs
                    .filter((w) => w.org_alias === org)
                    .map((w) => (
                      <MenuItem key={w.id} onSelect={() => w.id !== currentWs && openWorkspace(w.id)}>
                        {w.id === currentWs ? <Check /> : <span className="size-[var(--icon-size)]" />} {w.name}
                      </MenuItem>
                    ))}
                </div>
              ))}
            </MenuSubContent>
          </MenuSub>
        )}
        <MenuSub>
          <MenuSubTrigger value={theme === "system" ? "System" : theme === "dark" ? "Dark" : "Light"}>
            <span className="flex items-center gap-2">
              {dark ? <Moon className="size-4 text-muted" /> : <Sun className="size-4 text-muted" />}
              <span>Theme</span>
            </span>
          </MenuSubTrigger>
          <MenuSubContent sideOffset={8}>
            <MenuItem onSelect={() => changeTheme("light")}>
              <Sun /> Light
              {theme === "light" && <Check className="ml-auto size-4" />}
            </MenuItem>
            <MenuItem onSelect={() => changeTheme("dark")}>
              <Moon /> Dark
              {theme === "dark" && <Check className="ml-auto size-4" />}
            </MenuItem>
            <MenuItem onSelect={() => changeTheme("system")}>
              <Laptop /> System
              {theme === "system" && <Check className="ml-auto size-4" />}
            </MenuItem>
          </MenuSubContent>
        </MenuSub>
        {children}
        <MenuSeparator />
        <MenuItem onSelect={() => void signOut()}>
          <LogOut /> Sign out
        </MenuItem>
      </MenuContent>
    </Menu>
  );
}

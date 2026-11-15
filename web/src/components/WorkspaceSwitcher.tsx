import { Check, ChevronsUpDown } from "lucide-react";
import { Menu, MenuContent, MenuItem, MenuLabel, MenuSeparator, MenuTrigger, useSidebarCollapsed } from "@/design";
import type { WorkspaceInfo } from "@/api";
import { openWorkspace } from "@/site";

/** The name of the workspace you are in; open it to move to another, like in ChatGPT/Databricks. */
export function WorkspaceSwitcher({ current, all }: { current: string; all: WorkspaceInfo[] }) {
  const collapsed = useSidebarCollapsed();
  const here = all.find((w) => w.id === current);
  const orgs = [...new Set(all.map((w) => w.org_alias))];
  const initials = (here?.name || "W").slice(0, 2).toUpperCase();

  return (
    <Menu>
      <MenuTrigger asChild>
        {collapsed ? (
          <button
            type="button"
            className="flex size-8 mx-auto cursor-pointer items-center justify-center rounded-md bg-accent/20 text-xs font-semibold text-accent transition-colors hover:bg-accent/30 focus-visible:outline-2 focus-visible:outline-accent"
            aria-label={`Switch workspace (current: ${here?.name ?? "Workspace"})`}
            title={here?.name ?? "Workspace"}
          >
            {initials}
          </button>
        ) : (
          <button
            type="button"
            className="flex h-control-md w-full min-w-0 cursor-pointer items-center gap-2 rounded-md px-2 text-left transition-colors hover:bg-card-hover focus-visible:outline-2 focus-visible:outline-accent"
            aria-label="Switch workspace"
          >
            <div className="flex size-5 shrink-0 items-center justify-center rounded bg-accent/20 text-2xs font-semibold text-accent">
              {initials}
            </div>
            <div className="min-w-0 flex-1">
              <p className="truncate text-xs font-medium text-foreground">{here?.name ?? "Workspace"}</p>
            </div>
            <ChevronsUpDown className="size-3.5 shrink-0 text-muted" aria-hidden />
          </button>
        )}
      </MenuTrigger>
      <MenuContent side="top" align="start" className="min-w-48">
        {orgs.map((org, i) => (
          <div key={org}>
            {i > 0 && <MenuSeparator />}
            <MenuLabel>{org}</MenuLabel>
            {all
              .filter((w) => w.org_alias === org)
              .map((w) => (
                <MenuItem key={w.id} onSelect={() => w.id !== current && openWorkspace(w.id)}>
                  {w.id === current ? <Check /> : <span className="size-[var(--icon-size)]" />} {w.name}
                </MenuItem>
              ))}
          </div>
        ))}
      </MenuContent>
    </Menu>
  );
}

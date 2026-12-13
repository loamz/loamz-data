import { BookOpen, Bot, CircleCheck, GraduationCap, History, PanelLeft, Settings, Plug, Waypoints, type LucideIcon } from "lucide-react";
import { useState, type ReactNode } from "react";
import { Button, SidebarItem, cn } from "@/design";
import { Collapsed } from "@/design/layout/Workbench";
import { hrefOf, navigate, type Route } from "@/route";

type Entry = { label: string; icon: LucideIcon; place: string };

const GROUPS: { label: string; entries: Entry[] }[] = [
  {
    label: "BUILD",
    entries: [
      { label: "Agents", icon: Bot, place: "/agents" },
      { label: "Connections", icon: Plug, place: "/connections" },
      { label: "Skills", icon: GraduationCap, place: "/skills" },
      { label: "Knowledge", icon: BookOpen, place: "/knowledge" },
      { label: "Workflows", icon: Waypoints, place: "/workflows" },
    ],
  },
  {
    label: "OBSERVE",
    entries: [
      { label: "Runs", icon: History, place: "/runs" },
      { label: "Approvals", icon: CircleCheck, place: "/approvals" },
    ],
  },
  // Budget, audit and erasing a person; the Agents screen itself says who may see them.
  { label: "MANAGE", entries: [{ label: "Settings", icon: Settings, place: "/settings" }] },
];

/** The part of the Agents console a place is in: `/workflows` for `/workflows/run?id=…`. */
const partOf = (place: string) => /^\/[^/?]*/.exec(place)?.[0];

/** Chat has its own sidebar inside the frame: it stands alone, as MLflow does, and is an entry of its own in the main sidebar. */
export const isChat = (place: string) => partOf(place) === "/chat";

const KEY = "loamz.agents.sidebar.collapsed";

/**
 * The second sidebar of Agents. It collapses to icons, as MLflow's does; the choice is remembered in this browser.
 * Chat is in here too, without the sidebar: the frame then stays where it is in the page, and moving between the two does not load it again.
 */
export function AgentsArea({ ws, place, children }: { ws: string; place: string; children: ReactNode }) {
  const [collapsed, setCollapsed] = useState(() => {
    try {
      return localStorage.getItem(KEY) === "1";
    } catch {
      return false;
    }
  });
  const toggle = () => {
    setCollapsed(!collapsed);
    try {
      localStorage.setItem(KEY, collapsed ? "0" : "1");
    } catch {
      /* storage blocked: the choice lasts until the page closes */
    }
  };
  const alone = isChat(place);
  return (
    <div className="boxed flex h-full min-h-0 flex-col md:flex-row">
      {!alone && (
        <Collapsed.Provider value={collapsed}>
          <nav
            aria-label="Agents"
            className={cn("flex shrink-0 gap-0.5 overflow-x-auto border-b border-border p-2 md:flex-col md:overflow-y-auto md:border-r md:border-b-0", collapsed ? "md:w-12" : "md:w-[11.5rem]")}
          >
            <div className={cn("-mt-2 hidden h-12 shrink-0 items-center md:flex", collapsed ? "justify-center" : "justify-between pl-3")}>
              {!collapsed && <span className="text-sm font-semibold">Agents</span>}
              <Button variant="ghost" size="icon-sm" className={collapsed ? "size-8" : undefined} aria-label={collapsed ? "Expand sidebar" : "Collapse sidebar"} aria-expanded={!collapsed} onClick={toggle}>
                <PanelLeft />
              </Button>
            </div>
            {GROUPS.map((group, i) => (
              <div key={group.label} className={cn("flex gap-0.5 md:flex-col", collapsed ? (i > 0 && "md:mt-2") : "md:mb-3")}>
                {collapsed ? (
                  i > 0 && <hr className="mx-1 mb-1 hidden border-border md:block" />
                ) : (
                  <p className="hidden px-3 pb-1 text-2xs font-medium tracking-wide text-muted md:block">{group.label}</p>
                )}
                {group.entries.map((entry) => {
                  const to: Route = { screen: "agents", ws, place: entry.place };
                  return (
                    <SidebarItem key={entry.label} icon={entry.icon} active={partOf(place) === entry.place} href={hrefOf(to)} onClick={navigate(to)}>
                      {entry.label}
                    </SidebarItem>
                  );
                })}
              </div>
            ))}
          </nav>
        </Collapsed.Provider>
      )}
      <div className={cn("min-h-0 min-w-0 flex-1", !alone && "boxed-body")}>{children}</div>
    </div>
  );
}

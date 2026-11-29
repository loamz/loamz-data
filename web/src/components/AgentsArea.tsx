import { BookOpen, Bot, CircleCheck, GraduationCap, History, PanelLeft, Settings, Waypoints, Wrench, type LucideIcon } from "lucide-react";
import { useState, type ReactNode } from "react";
import { Button, SidebarItem, cn } from "@/design";
import { Collapsed } from "@/design/layout/Workbench";
import { hrefOf, navigate, type Route } from "@/route";

type Entry = { label: string; icon: LucideIcon; to: Route; active: boolean };

/** Does this place belong to the Agents entry of the main sidebar? Traces, evaluation and prompts are MLflow's own screens, a second entry. */
export function inAgents(route: Route): boolean {
  // Chat is the Agents app's own screens, with its own sidebar: it stands alone, as MLflow does.
  if (route.screen === "agents" && route.view === "chat") return false;
  return ["agents", "knowledge", "workflows"].includes(route.screen);
}

function groups(ws: string, route: Route): { label: string; entries: Entry[] }[] {
  const agents = route.screen === "agents" ? route : null;
  const approvals = route.screen === "workflows" && !route.id && route.tab === "approvals";
  return [
    {
      label: "BUILD",
      entries: [
        { label: "Agents", icon: Bot, to: { screen: "agents", ws, id: null }, active: !!agents && !agents.view },
        { label: "Tools", icon: Wrench, to: { screen: "agents", ws, id: null, view: "tools" }, active: agents?.view === "tools" },
        { label: "Skills", icon: GraduationCap, to: { screen: "agents", ws, id: null, view: "skills" }, active: agents?.view === "skills" },
        { label: "Knowledge", icon: BookOpen, to: { screen: "knowledge", ws, id: null }, active: route.screen === "knowledge" },
        { label: "Workflows", icon: Waypoints, to: { screen: "workflows", ws, id: null, tab: "steps", run: null }, active: route.screen === "workflows" && !approvals },
      ],
    },
    {
      label: "OBSERVE",
      entries: [
        { label: "Runs", icon: History, to: { screen: "agents", ws, id: null, view: "runs" }, active: agents?.view === "runs" },
        { label: "Approvals", icon: CircleCheck, to: { screen: "workflows", ws, id: null, tab: "approvals", run: null }, active: approvals },
      ],
    },
    // Budget, audit, the workflow identity and erasing a person; the Agents screen itself says who may see them.
    { label: "MANAGE", entries: [{ label: "Settings", icon: Settings, to: { screen: "agents", ws, id: null, view: "settings" }, active: agents?.view === "settings" }] },
  ];
}

const KEY = "loamz.agents.sidebar.collapsed";

/** The second sidebar of Agents. It collapses to icons, as MLflow's does; the choice is remembered in this browser. */
export function AgentsArea({ ws, route, children }: { ws: string; route: Route; children: ReactNode }) {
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
  return (
    <div className="boxed flex h-full min-h-0 flex-col md:flex-row">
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
          {groups(ws, route).map((group, i) => (
            <div key={group.label} className={cn("flex gap-0.5 md:flex-col", collapsed ? (i > 0 && "md:mt-2") : "md:mb-3")}>
              {collapsed ? (
                i > 0 && <hr className="mx-1 mb-1 hidden border-border md:block" />
              ) : (
                <p className="hidden px-3 pb-1 text-2xs font-medium tracking-wide text-muted md:block">{group.label}</p>
              )}
              {group.entries.map((e) => (
                <SidebarItem key={e.label} icon={e.icon} active={e.active} href={hrefOf(e.to)} onClick={navigate(e.to)}>
                  {e.label}
                </SidebarItem>
              ))}
            </div>
          ))}
        </nav>
      </Collapsed.Provider>
      <div className="boxed-body min-h-0 min-w-0 flex-1">{children}</div>
    </div>
  );
}

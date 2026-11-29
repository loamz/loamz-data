import { Activity, BookOpen, Bot, CircleCheck, History, MessageSquareText, Waypoints, Wrench, type LucideIcon } from "lucide-react";
import type { ReactNode } from "react";
import { SidebarItem, cn } from "@/design";
import { Collapsed } from "@/design/layout/Workbench";
import { hrefOf, navigate, type Route } from "@/route";

type Entry = { label: string; icon: LucideIcon; to: Route; active: boolean };

/** Does this place belong to Agents? The main sidebar has one entry for all of them. */
export function inAgents(route: Route): boolean {
  return ["agents", "knowledge", "workflows", "agent-traces", "prompts", "mlflow-prompt"].includes(route.screen);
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
        { label: "Knowledge", icon: BookOpen, to: { screen: "knowledge", ws, id: null }, active: route.screen === "knowledge" },
        { label: "Workflows", icon: Waypoints, to: { screen: "workflows", ws, id: null, tab: "steps", run: null }, active: route.screen === "workflows" && !approvals },
      ],
    },
    {
      label: "OBSERVE",
      entries: [
        { label: "Runs", icon: History, to: { screen: "agents", ws, id: null, view: "runs" }, active: agents?.view === "runs" },
        { label: "Traces", icon: Activity, to: { screen: "agent-traces", ws, id: null }, active: route.screen === "agent-traces" },
        { label: "Approvals", icon: CircleCheck, to: { screen: "workflows", ws, id: null, tab: "approvals", run: null }, active: approvals },
      ],
    },
    {
      label: "IMPROVE",
      entries: [{ label: "Prompts", icon: MessageSquareText, to: { screen: "prompts", ws }, active: route.screen === "prompts" || route.screen === "mlflow-prompt" }],
    },
  ];
}

/** The second sidebar of Agents. Beside MLflow's own screens (which bring a sidebar of theirs) it narrows to icons. */
export function AgentsArea({ ws, route, children }: { ws: string; route: Route; children: ReactNode }) {
  const narrow = route.screen === "agent-traces" && !!route.id;
  return (
    <div className="flex h-full min-h-0 flex-col md:flex-row">
      <Collapsed.Provider value={narrow}>
        <nav
          aria-label="Agents"
          className={cn("flex shrink-0 gap-0.5 overflow-x-auto border-b border-border p-2 md:flex-col md:overflow-y-auto md:border-r md:border-b-0", narrow ? "md:w-14" : "md:w-48")}
        >
          {groups(ws, route).map((group) => (
            <div key={group.label} className="flex gap-0.5 md:mb-3 md:flex-col">
              {!narrow && <p className="hidden px-3 pb-1 text-2xs font-medium tracking-wide text-muted md:block">{group.label}</p>}
              {group.entries.map((e) => (
                <SidebarItem key={e.label} icon={e.icon} active={e.active} href={hrefOf(e.to)} onClick={navigate(e.to)}>
                  {e.label}
                </SidebarItem>
              ))}
            </div>
          ))}
        </nav>
      </Collapsed.Provider>
      <div className="min-h-0 min-w-0 flex-1">{children}</div>
    </div>
  );
}

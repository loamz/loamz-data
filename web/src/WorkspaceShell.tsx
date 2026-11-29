import {
  Activity,
  MessageSquare,
  Bell,
  Box,
  BookOpen,
  Building2,
  Cpu,
  Sigma,
  SquareTerminal,
  Database,
  FlaskConical,
  Waypoints,
  BrainCircuit,
  Workflow,
  LayoutDashboard,
  FolderTree,
  LockKeyhole,
  MessageSquareQuote,
  PanelLeft,
  Settings as Gear,
  type LucideIcon,
} from "lucide-react";
import { Suspense, lazy, useEffect, type ReactNode } from "react";
import { centralOrigin } from "./site";
import { Button, MenuItem, PageEmpty, Page, Sidebar, SidebarGroup, SidebarItem, TopBar, Workbench, cn, useSidebarCollapsed } from "@/design";
import * as api from "./api";
import { GlobalSearch } from "./components/GlobalSearch";
import { Link, ThemeButton, UserMenu } from "./components/RailParts";
import { useLoad, usePath } from "./hooks";
import { Mark } from "./Mark";
import { WorkspaceSwitcher } from "./components/WorkspaceSwitcher";
import { mayOpen, startOf } from "./roles";
import { go, hrefOf, navigate, parseRoute, type Route } from "./route";
import { Catalog } from "./screens/Catalog";
import { JobRuns } from "./screens/JobRuns";
import { AgentsArea, inAgents } from "./components/AgentsArea";
import { AgentChat, agentsChatUrl } from "./screens/agents/AgentChat";
import { Run } from "./screens/Run";
import { Settings } from "./screens/Settings";
import { Workspace } from "./screens/Workspace";
import { KindList } from "./screens/ai/KindList";

// The code editor is the heaviest part of the app and only two screens use it, so they are loaded when first opened.
const Workflows = lazy(() => import("./screens/workflows/Workflows").then((m) => ({ default: m.Workflows })));
const Agents = lazy(() => import("./screens/agents/Agents").then((m) => ({ default: m.Agents })));
const Serving = lazy(() => import("./screens/serving/Serving").then((m) => ({ default: m.Serving })));
const Features = lazy(() => import("./screens/features/Features").then((m) => ({ default: m.Features })));
const Knowledge = lazy(() => import("./screens/knowledge/Knowledge").then((m) => ({ default: m.Knowledge })));
const Gateway = lazy(() => import("./screens/gateway/Gateway").then((m) => ({ default: m.Gateway })));
const Compute = lazy(() => import("./screens/Compute").then((m) => ({ default: m.Compute })));
const DashboardsView = lazy(() => import("./screens/DashboardsView").then((m) => ({ default: m.DashboardsView })));
const MlflowView = lazy(() => import("./screens/MlflowView").then((m) => ({ default: m.MlflowView })));
const MlflowExperiment = lazy(() => import("./screens/MlflowView").then((m) => ({ default: m.MlflowExperiment })));
const MlflowPrompt = lazy(() => import("./screens/ai/Prompt").then((m) => ({ default: m.Prompt })));
const MlflowModel = lazy(() => import("./screens/ai/Model").then((m) => ({ default: m.Model })));
const PipelinesList = lazy(() => import("./screens/pipelines/PipelinesList").then((m) => ({ default: m.PipelinesList })));
const PipelineDetail = lazy(() => import("./screens/pipelines/PipelineDetail").then((m) => ({ default: m.PipelineDetail })));
const AlertsList = lazy(() => import("./screens/alerts/AlertsList").then((m) => ({ default: m.AlertsList })));
const AlertDetail = lazy(() => import("./screens/alerts/AlertDetail").then((m) => ({ default: m.AlertDetail })));

/** The search at the top of the sidebar: a field with room below it; collapsed, one more icon in the column. */
function SearchSlot({ ws }: { ws: string }) {
  const collapsed = useSidebarCollapsed();
  return (
    <div className={collapsed ? "-mb-2 -mt-1" : "pb-2"}>
      <GlobalSearch ws={ws} inSidebar />
    </div>
  );
}

function SidebarHeader({ collapsed, toggle }: { collapsed: boolean; toggle: () => void }) {
  if (collapsed) {
    return (
      <div className="flex w-full items-center justify-center">
        <button
          type="button"
          onClick={toggle}
          aria-label="Expand sidebar"
          title="Expand sidebar"
          className="flex size-8 cursor-pointer items-center justify-center rounded-md text-muted transition-colors hover:bg-card-hover hover:text-foreground focus-visible:outline-2 focus-visible:outline-accent"
        >
          <PanelLeft className="size-4" />
        </button>
      </div>
    );
  }
  return (
    <div className="flex w-full items-center justify-between px-2.5">
      <div className="flex min-w-0 items-center gap-2">
        <Mark size={22} />
        <span className="truncate text-sm font-semibold tracking-tight text-foreground">Loamz</span>
      </div>
      <button
        type="button"
        onClick={toggle}
        aria-label="Collapse sidebar"
        title="Collapse sidebar"
        className="flex size-7 shrink-0 cursor-pointer items-center justify-center rounded-md text-muted transition-colors hover:bg-card-hover hover:text-foreground focus-visible:outline-2 focus-visible:outline-accent"
      >
        <PanelLeft className="size-4" />
      </button>
    </div>
  );
}

/** Places of Agents get its second sidebar beside them; everything else is the page alone. */
function Framed({ ws, route, children }: { ws: string; route: Route; children: ReactNode }) {
  if (!inAgents(route)) return <>{children}</>;
  return (
    <AgentsArea ws={ws} route={route}>
      {children}
    </AgentsArea>
  );
}

/**
 * One workspace, as a website of its own. Everything in it belongs to this workspace, and nothing links back out: not to Home, not to the
 * account console. Signing out is the only way to leave (the switcher on a page jumps to another workspace's own site).
 */
export function WorkspaceShell({ ws }: { ws: string }) {
  const route = parseRoute(usePath(), "workspace", ws);
  const who = useLoad(api.me, "me");
  const me = who.data;
  const mine = me?.workspaces.find((w) => w.id === ws);
  const role = mine?.role;

  const places: {
    to: Route;
    label: string;
    icon: LucideIcon;
    active: boolean;
    show: boolean;
    group: "top" | "sql" | "ai" | "agents" | "compute" | "admin";
  }[] = [
    // Top
    { to: { screen: "files", ws }, label: "Workspace", icon: FolderTree, active: route.screen === "files", show: true, group: "top" },
    { to: { screen: "catalog", ws, id: null }, label: "Catalog", icon: Database, active: route.screen === "catalog", show: true, group: "top" },
    { to: { screen: "pipelines", ws }, label: "Pipelines", icon: Workflow, active: ["pipelines", "pipeline", "runs", "run"].includes(route.screen), show: true, group: "top" },

    // Compute
    { to: { screen: "compute", ws }, label: "Compute", icon: Cpu, active: route.screen === "compute", show: true, group: "compute" },

    // BI
    // Both are Superset's own screens; SQL Lab is a place of its own here, as Databricks' SQL editor is. A viewer has dashboards only.
    { to: { screen: "dashboards", ws, to: "sqllab/" }, label: "SQL editor", icon: SquareTerminal, active: route.screen === "dashboards" && route.to.startsWith("sqllab"), show: role !== "viewer", group: "sql" },
    { to: { screen: "dashboards", ws, to: "" }, label: "Analytics", icon: LayoutDashboard, active: route.screen === "dashboards" && !route.to.startsWith("sqllab"), show: true, group: "sql" },
    { to: { screen: "alerts", ws }, label: "Alerts", icon: Bell, active: ["alerts", "alert", "alert-new"].includes(route.screen), show: true, group: "sql" },

    // Data engineering

    // Models (experiments, serving, features, LLM endpoints) and Agents (agents, knowledge): core ML apart from the wiring around it
    // The Agents app's chat, framed with its own sidebar; there only when its address is configured.
    { to: { screen: "agents", ws, id: null, view: "chat" }, label: "Chat", icon: MessageSquare, active: route.screen === "agents" && route.view === "chat", show: !!agentsChatUrl, group: "agents" },
    // Our own screens, with a second sidebar: agents, tools, knowledge, workflows, runs and approvals.
    { to: { screen: "agents", ws, id: null }, label: "Agents", icon: BrainCircuit, active: inAgents(route), show: true, group: "agents" },
    { to: { screen: "mlflow-view", ws, to: "", genai: true }, label: "MLflow GenAI", icon: Activity, active: ["prompts", "mlflow-prompt", "gateway"].includes(route.screen) || (route.screen === "mlflow-view" && !!route.genai), show: true, group: "agents" },
    // MLflow's own screens, twice: model training here under Models, GenAI (traces, evaluation, prompts, playground) under Agents.
    { to: { screen: "mlflow-view", ws, to: "" }, label: "MLflow", icon: FlaskConical, active: ["experiments", "models", "mlflow-experiment", "mlflow-model"].includes(route.screen) || (route.screen === "mlflow-view" && !route.genai), show: true, group: "ai" },
    { to: { screen: "serving", ws, id: null }, label: "Serving", icon: Cpu, active: route.screen === "serving", show: true, group: "ai" },
    { to: { screen: "features", ws, id: null }, label: "Features", icon: Sigma, active: route.screen === "features", show: true, group: "ai" },
  ];

  // A role opens some places only; the server refuses the rest, and what it would refuse is not shown.
  // Nothing is listed until the role is known: an unknown role must not look like an admin's, even for a moment.
  const shown = me ? places.filter((p) => p.show && mayOpen(role, p.to.screen)) : [];
  useEffect(() => {
    if (mine && !mayOpen(role, route.screen)) go(startOf(role, ws));
  }, [mine, role, route.screen, ws]);
  const item = (p: (typeof places)[number]) => (
    <SidebarItem key={p.label} icon={p.icon} active={p.active} href={hrefOf(p.to)} onClick={navigate(p.to)}>
      {p.label}
    </SidebarItem>
  );

  return (
    <div className="workspace-shell h-full">
      <Workbench
        side={
          <Sidebar
            header={({ collapsed, toggle }) => <SidebarHeader collapsed={collapsed} toggle={toggle} />}
            footer={
              <UserMenu me={me} currentWs={ws} allWs={me?.workspaces} sidebar>
                {mine?.admin && (
                  <MenuItem onSelect={() => go({ screen: "settings", ws, tab: "members" })}>
                    <Gear /> Settings
                  </MenuItem>
                )}
                <MenuItem onSelect={() => location.assign(centralOrigin)}>
                  <Building2 /> Organizations
                </MenuItem>
              </UserMenu>
            }
          >
            <SearchSlot ws={ws} />
            <SidebarGroup>{shown.filter((p) => p.group === "top").map(item)}</SidebarGroup>
            <SidebarGroup>{shown.filter((p) => p.group === "compute").map(item)}</SidebarGroup>
            <SidebarGroup label="BI">{shown.filter((p) => p.group === "sql").map(item)}</SidebarGroup>
            <SidebarGroup label="MODELS">{shown.filter((p) => p.group === "ai").map(item)}</SidebarGroup>
            <SidebarGroup label="AGENTS">{shown.filter((p) => p.group === "agents").map(item)}</SidebarGroup>
          </Sidebar>
        }
      >
        <nav aria-label="Pages" className="fixed inset-x-0 bottom-0 z-20 flex items-center justify-start gap-1 overflow-x-auto border-t border-border bg-sidebar px-2 py-1 md:hidden">
          {shown.map(({ to, label, icon: Icon, active }) => (
            <Button key={label} asChild variant="ghost" size="icon" className={cn("shrink-0", active && "bg-accent/20 text-accent hover:bg-accent/20")}>
              <Link to={to} aria-label={label} aria-current={active ? "page" : undefined}>
                <Icon />
              </Link>
            </Button>
          ))}
        </nav>
        <div className="h-full min-h-0 pb-12 md:pb-0">
          {me && !mine ? (
            <Page title="Workspace not available">
              <PageEmpty
                icon={LockKeyhole}
                title="This workspace is not available to you"
                action={<Button onClick={() => location.assign(centralOrigin)}>Go to your workspaces</Button>}
              >
                It was removed, or you are not part of it. If you should be, ask an admin of the workspace to add you, then sign in again.
              </PageEmpty>
            </Page>
          ) : (
            <Framed ws={ws} route={route}>
            <div key={route.screen} className="loamz-fade h-full min-h-0">
              {route.screen === "files" && <Workspace ws={ws} me={me} />}
              {route.screen === "catalog" && <Catalog ws={ws} id={route.id} me={me} />}
              <Suspense fallback={null}>
                {route.screen === "agents" &&
                  (route.view === "chat" ? <AgentChat ws={ws} /> : <Agents ws={ws} id={route.id} view={route.view} />)}
                {route.screen === "serving" && <Serving ws={ws} id={route.id} me={me} />}
                {route.screen === "features" && <Features ws={ws} id={route.id} />}
                {route.screen === "knowledge" && <Knowledge ws={ws} id={route.id} />}
                {route.screen === "workflows" && <Workflows ws={ws} id={route.id} tab={route.tab} run={route.run} />}
                {route.screen === "gateway" && <Gateway ws={ws} admin={!!mine?.admin} />}
                {route.screen === "compute" && <Compute ws={ws} me={me} />}
                {route.screen === "mlflow-experiment" && <MlflowExperiment key={route.id} ws={ws} id={route.id} />}
                {route.screen === "mlflow-view" && <MlflowView key={route.genai ? "genai" : "training"} ws={ws} to={route.to} genai={route.genai} />}
                {route.screen === "pipelines" && <PipelinesList ws={ws} me={me} />}
                {route.screen === "pipeline" && <PipelineDetail ws={ws} id={route.id} me={me} />}
                {route.screen === "dashboards" && <DashboardsView ws={ws} to={route.to} viewer={role === "viewer"} />}
                {route.screen === "mlflow-prompt" && <MlflowPrompt key={route.id} ws={ws} id={route.id} />}
                {route.screen === "mlflow-model" && <MlflowModel key={route.id} ws={ws} id={route.id} />}
                {route.screen === "alerts" && <AlertsList ws={ws} me={me} />}
                {route.screen === "alert" && <AlertDetail ws={ws} id={route.id} me={me} />}
                {route.screen === "alert-new" && <AlertDetail ws={ws} me={me} />}
              </Suspense>
              {route.screen === "runs" && <JobRuns ws={ws} />}
              {route.screen === "run" && <Run ws={ws} id={route.id} />}
              {route.screen === "experiments" && <KindList ws={ws} kind="experiment" me={me} />}
              {route.screen === "models" && <KindList ws={ws} kind="model" me={me} />}
              {route.screen === "prompts" && <KindList ws={ws} kind="prompt" me={me} />}
              {route.screen === "settings" && <Settings ws={ws} tab={route.tab} me={me} />}
            </div>
            </Framed>
          )}
        </div>
      </Workbench>
    </div>
  );
}

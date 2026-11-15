import {
  Bell,
  Bot,
  Box,
  BookOpen,
  MessageCircle,
  Waypoints,
  Building2,
  Briefcase,
  Cpu,
  Table2,
  Database,
  FlaskConical,
  Workflow,
  LayoutDashboard,
  FolderTree,
  LockKeyhole,
  MessageSquareQuote,
  PanelLeft,
  Settings as Gear,
  TerminalSquare,
  type LucideIcon,
} from "lucide-react";
import { Suspense, lazy, useState } from "react";
import { centralOrigin } from "./site";
import { Button, Dialog, DialogContent, DialogFooter, Input, MenuItem, PageEmpty, Page, Sidebar, SidebarGroup, SidebarItem, TopBar, Workbench, cn, toast, useSidebarCollapsed } from "@/design";
import * as api from "./api";
import { GlobalSearch } from "./components/GlobalSearch";
import { Link, ThemeButton, UserMenu } from "./components/RailParts";
import { useLoad, usePath } from "./hooks";
import { Mark } from "./Mark";
import { WorkspaceSwitcher } from "./components/WorkspaceSwitcher";
import { go, hrefOf, navigate, parseRoute, withMock, type Route } from "./route";
import { Catalog } from "./screens/Catalog";
import { Jobs } from "./screens/Jobs";
import { JobDetail } from "./screens/JobDetail";
import { Queries } from "./screens/Queries";
import { Run } from "./screens/Run";
import { Settings } from "./screens/Settings";
import { Workspace } from "./screens/Workspace";
import { KindList } from "./screens/ai/KindList";

// The code editor is the heaviest part of the app and only two screens use it, so they are loaded when first opened.
const Agents = lazy(() => import("./screens/agents/Agents").then((m) => ({ default: m.Agents })));
const Serving = lazy(() => import("./screens/serving/Serving").then((m) => ({ default: m.Serving })));
const Features = lazy(() => import("./screens/features/Features").then((m) => ({ default: m.Features })));
const Knowledge = lazy(() => import("./screens/knowledge/Knowledge").then((m) => ({ default: m.Knowledge })));
const Playground = lazy(() => import("./screens/gateway/Playground").then((m) => ({ default: m.Playground })));
const Gateway = lazy(() => import("./screens/gateway/Gateway").then((m) => ({ default: m.Gateway })));
const SqlEditor = lazy(() => import("./screens/SqlEditor").then((m) => ({ default: m.SqlEditor })));
const QueryHistory = lazy(() => import("./screens/QueryHistory").then((m) => ({ default: m.QueryHistory })));
const Compute = lazy(() => import("./screens/Compute").then((m) => ({ default: m.Compute })));
const DashboardsView = lazy(() => import("./screens/DashboardsView").then((m) => ({ default: m.DashboardsView })));
const AirflowView = lazy(() => import("./screens/AirflowView").then((m) => ({ default: m.AirflowView })));
const MlflowView = lazy(() => import("./screens/MlflowView").then((m) => ({ default: m.MlflowView })));
const MlflowExperiment = lazy(() => import("./screens/MlflowView").then((m) => ({ default: m.MlflowExperiment })));
const MlflowPrompt = lazy(() => import("./screens/ai/Prompt").then((m) => ({ default: m.Prompt })));
const MlflowModel = lazy(() => import("./screens/ai/Model").then((m) => ({ default: m.Model })));
const PipelinesList = lazy(() => import("./screens/pipelines/PipelinesList").then((m) => ({ default: m.PipelinesList })));
const PipelineDetail = lazy(() => import("./screens/pipelines/PipelineDetail").then((m) => ({ default: m.PipelineDetail })));
const AlertsList = lazy(() => import("./screens/alerts/AlertsList").then((m) => ({ default: m.AlertsList })));
const AlertDetail = lazy(() => import("./screens/alerts/AlertDetail").then((m) => ({ default: m.AlertDetail })));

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
        <span className="truncate text-sm font-semibold tracking-tight text-foreground">Loamz Data</span>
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

/**
 * One workspace, as a website of its own. Everything in it belongs to this workspace, and nothing links back out: not to Home, not to the
 * account console. Signing out is the only way to leave (the switcher on a page jumps to another workspace's own site).
 */
export function WorkspaceShell({ ws }: { ws: string }) {
  const route = parseRoute(usePath(), "workspace", ws);
  const who = useLoad(api.me, "me");
  const me = who.data;
  const mine = me?.workspaces.find((w) => w.id === ws);
  const [newNotebookOpen, setNewNotebookOpen] = useState(false);
  const [notebookName, setNotebookName] = useState("");
  const [creatingNb, setCreatingNb] = useState(false);

  const handleCreateNotebook = async () => {
    let name = notebookName.trim().replace(/^\/+/, "");
    if (!name) return;
    if (!/\.ipynb$/i.test(name)) name = `${name}.ipynb`;
    setCreatingNb(true);
    try {
      const places = await api.codePlaces(ws);
      const volume = places.home.id;
      const template = api.standardNotebookTemplate(name);
      await api.upload(ws, volume, name, new Blob([template], { type: "application/json" }));
      void api.startKernel(ws, "default").catch(() => undefined);
      setNewNotebookOpen(false);
      setNotebookName("");
      toast.success("Created notebook", name);
      go({ screen: "files", ws });
    } catch (e) {
      toast.error("Could not create notebook", e instanceof Error ? e.message : "");
    } finally {
      setCreatingNb(false);
    }
  };

  const places: {
    to: Route;
    label: string;
    icon: LucideIcon;
    active: boolean;
    show: boolean;
    group: "top" | "sql" | "data" | "ai" | "compute" | "admin";
  }[] = [
    // Top
    { to: { screen: "files", ws }, label: "Workspace", icon: FolderTree, active: route.screen === "files", show: true, group: "top" },
    { to: { screen: "catalog", ws, id: null }, label: "Catalog", icon: Database, active: route.screen === "catalog", show: true, group: "top" },

    // Compute
    { to: { screen: "compute", ws }, label: "Compute", icon: Cpu, active: route.screen === "compute", show: true, group: "compute" },

    // SQL
    { to: { screen: "sql", ws }, label: "SQL editor", icon: TerminalSquare, active: ["sql", "queries", "history"].includes(route.screen), show: true, group: "sql" },
    { to: { screen: "dashboards", ws, to: "" }, label: "Dashboards", icon: LayoutDashboard, active: route.screen === "dashboards", show: true, group: "sql" },

    // Data engineering
    { to: { screen: "jobs", ws }, label: "Jobs", icon: Briefcase, active: ["jobs", "job", "runs", "run"].includes(route.screen), show: true, group: "data" },
    { to: { screen: "pipelines", ws }, label: "Pipelines", icon: Workflow, active: ["pipelines", "pipeline", "pipelines-airflow"].includes(route.screen), show: true, group: "data" },

    // AI/ML
    { to: { screen: "agents", ws, id: null }, label: "Agents", icon: Bot, active: route.screen === "agents", show: true, group: "ai" },
    { to: { screen: "serving", ws, id: null }, label: "Serving", icon: Cpu, active: route.screen === "serving", show: true, group: "ai" },
    { to: { screen: "features", ws, id: null }, label: "Features", icon: Table2, active: route.screen === "features", show: true, group: "ai" },
    { to: { screen: "knowledge", ws, id: null }, label: "Knowledge", icon: BookOpen, active: route.screen === "knowledge", show: true, group: "ai" },
    { to: { screen: "playground", ws }, label: "Playground", icon: MessageCircle, active: route.screen === "playground", show: true, group: "ai" },
    { to: { screen: "gateway", ws }, label: mine?.admin ? "AI Gateway" : "Usage", icon: Waypoints, active: route.screen === "gateway", show: true, group: "ai" },
    // MLflow holds experiments, models, prompts, traces and evaluation for both ML and GenAI: one place, as Databricks' AI/ML group opens its own.
    { to: { screen: "mlflow-view", ws, to: "" }, label: "MLflow", icon: FlaskConical, active: ["experiments", "models", "prompts", "mlflow-experiment", "mlflow-model", "mlflow-prompt", "mlflow-view"].includes(route.screen), show: true, group: "ai" },

    // Alerts
    { to: { screen: "alerts", ws }, label: "Alerts", icon: Bell, active: ["alerts", "alert", "alert-new"].includes(route.screen), show: true, group: "sql" },
  ];

  const shown = places.filter((p) => p.show);
  const item = (p: (typeof places)[number]) => (
    <SidebarItem key={p.label} icon={p.icon} active={p.active} href={withMock(hrefOf(p.to), location.search)} onClick={navigate(p.to)}>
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
            <div className="flex flex-col gap-1.5 px-2 pb-2">
              <GlobalSearch ws={ws} inSidebar />
              <Button
                variant="primary"
                size="sm"
                className="w-full justify-start gap-2 text-xs"
                onClick={() => setNewNotebookOpen(true)}
              >
                <BookOpen className="size-3.5" />
                <span>New notebook</span>
              </Button>
            </div>
            <SidebarGroup>{shown.filter((p) => p.group === "top").map(item)}</SidebarGroup>
            <SidebarGroup>{shown.filter((p) => p.group === "compute").map(item)}</SidebarGroup>
            <SidebarGroup label="SQL">{shown.filter((p) => p.group === "sql").map(item)}</SidebarGroup>
            <SidebarGroup label="DATA ENGINEERING">{shown.filter((p) => p.group === "data").map(item)}</SidebarGroup>
            <SidebarGroup label="AI/ML">{shown.filter((p) => p.group === "ai").map(item)}</SidebarGroup>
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
            <>
              {route.screen === "files" && <Workspace ws={ws} me={me} />}
              {route.screen === "catalog" && <Catalog ws={ws} id={route.id} me={me} />}
              <Suspense fallback={null}>
                {route.screen === "agents" && <Agents ws={ws} id={route.id} />}
                {route.screen === "serving" && <Serving ws={ws} id={route.id} />}
                {route.screen === "features" && <Features ws={ws} id={route.id} />}
                {route.screen === "knowledge" && <Knowledge ws={ws} id={route.id} />}
                {route.screen === "playground" && <Playground ws={ws} />}
                {route.screen === "gateway" && <Gateway ws={ws} admin={!!mine?.admin} />}
                {route.screen === "sql" && <SqlEditor ws={ws} />}
                {route.screen === "history" && <QueryHistory ws={ws} me={me} />}
                {route.screen === "compute" && <Compute ws={ws} me={me} />}
                {route.screen === "mlflow-experiment" && <MlflowExperiment key={route.id} ws={ws} id={route.id} />}
                {route.screen === "mlflow-view" && <MlflowView ws={ws} to={route.to} />}
                {route.screen === "pipelines-airflow" && <AirflowView ws={ws} to={route.to} />}
                {route.screen === "pipelines" && <PipelinesList ws={ws} me={me} />}
                {route.screen === "pipeline" && <PipelineDetail ws={ws} id={route.id} me={me} />}
                {route.screen === "dashboards" && <DashboardsView ws={ws} to={route.to} />}
                {route.screen === "mlflow-prompt" && <MlflowPrompt key={route.id} ws={ws} id={route.id} />}
                {route.screen === "mlflow-model" && <MlflowModel key={route.id} ws={ws} id={route.id} />}
                {route.screen === "alerts" && <AlertsList ws={ws} me={me} />}
                {route.screen === "alert" && <AlertDetail ws={ws} id={route.id} me={me} />}
                {route.screen === "alert-new" && <AlertDetail ws={ws} queryId={route.queryId} me={me} />}
              </Suspense>
              {route.screen === "queries" && <Queries ws={ws} me={me} />}
              {route.screen === "jobs" && <Jobs ws={ws} initialTab="jobs" />}
              {route.screen === "runs" && <Jobs ws={ws} initialTab="runs" />}
              {route.screen === "job" && <JobDetail ws={ws} id={route.id} me={me} />}
              {route.screen === "run" && <Run ws={ws} id={route.id} />}
              {route.screen === "experiments" && <KindList ws={ws} kind="experiment" me={me} />}
              {route.screen === "models" && <KindList ws={ws} kind="model" me={me} />}
              {route.screen === "prompts" && <KindList ws={ws} kind="prompt" me={me} />}
              {route.screen === "settings" && <Settings ws={ws} tab={route.tab} me={me} />}
            </>
          )}
        </div>
      </Workbench>

      <Dialog open={newNotebookOpen} onOpenChange={(o) => !o && setNewNotebookOpen(false)}>
        <DialogContent title="New notebook" description="Creates a standard .ipynb Jupyter notebook with Python 3 and Loamz SDK in your files.">
          <form className="mt-4 space-y-4" onSubmit={(e) => { e.preventDefault(); void handleCreateNotebook(); }}>
            <Input autoFocus value={notebookName} onChange={(e) => setNotebookName(e.target.value)} placeholder="analysis.ipynb" aria-label="Notebook name" />
            <DialogFooter>
              <Button type="button" variant="secondary" onClick={() => setNewNotebookOpen(false)}>Cancel</Button>
              <Button type="submit" variant="primary" disabled={!notebookName.trim() || creatingNb}>Create notebook</Button>
            </DialogFooter>
          </form>
        </DialogContent>
      </Dialog>
    </div>
  );
}

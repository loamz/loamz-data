// The address is the screen. Real paths, so a link can be shared and the server can serve the page at any of them. There are
// two sites (see site.ts), each with its own paths:
//   account site    /                        Home
//                   /account/<org>[/<tab>]   the account console of an organization (tabs: workspaces, people, admins, activity, erase)
//   workspace site  /                        the workspace's overview: what you can do in it
//                   /catalog[/<id>]          its Catalog Explorer
//                   /dashboards[/<to>]       Superset dashboards and SQL Lab
//                   /runs/<id>               one run: how it went and what it printed
//                   /compute                 the compute work runs on
//                   /settings[/<tab>]        its members, service principals, storage and entitlements (tabs: members, principals, storage, entitlements, workspace)

import type { MouseEvent } from "react";

export type SettingsTab = "members" | "principals" | "secrets" | "connections" | "storage" | "entitlements" | "workspace";
export type WorkflowTab = "steps" | "runs" | "versions" | "triggers" | "approvals";
export type AccountTab = "workspaces" | "people" | "admins" | "activity" | "erase";

/** The place in MLflow's frame that means "its Playground, in the experiment you used last" (MLflow's Playground belongs to an experiment). */
export const PLAYGROUND = "playground";

export type Route =
  | { screen: "agents"; ws: string; id: string | null; view?: "chat" | "tools" | "runs" | "settings" | "skills" }
  | { screen: "home" }
  | { screen: "files"; ws: string }
  | { screen: "runs"; ws: string }
  | { screen: "run"; ws: string; id: string }
  | { screen: "gateway"; ws: string }
  | { screen: "experiments"; ws: string }
  | { screen: "models"; ws: string }
  | { screen: "prompts"; ws: string }
  | { screen: "serving"; ws: string; id: string | null }
  | { screen: "features"; ws: string; id: string | null }
  | { screen: "knowledge"; ws: string; id: string | null }
  | { screen: "workflows"; ws: string; id: string | null; tab: WorkflowTab; run: string | null }
  | { screen: "compute"; ws: string }
  | { screen: "catalog"; ws: string; id: string | null }
  | { screen: "mlflow-experiment"; ws: string; id: string }
  | { screen: "mlflow-prompt"; ws: string; id: string }
  | { screen: "mlflow-model"; ws: string; id: string }
  | { screen: "mlflow-view"; ws: string; to: string; genai?: boolean }
  | { screen: "pipelines"; ws: string }
  | { screen: "pipeline"; ws: string; id: string }
  | { screen: "dashboards"; ws: string; to: string }
  | { screen: "settings"; ws: string; tab: SettingsTab }
  | { screen: "alerts"; ws: string }
  | { screen: "alert"; ws: string; id: string }
  | { screen: "alert-new"; ws: string }
  | { screen: "account"; org: string; tab: AccountTab };

const SETTINGS_TABS: SettingsTab[] = ["members", "principals", "secrets", "connections", "storage", "entitlements", "workspace"];
const TABS: AccountTab[] = ["workspaces", "people", "admins", "activity", "erase"];
const WS = /^[0-9a-f-]{8,64}$/;

export function parseRoute(path: string, kind: "account" | "workspace", ws = ""): Route {
  const parts = path.split("/").filter(Boolean).map(decodeURIComponent);
  if (kind === "workspace") {
    // MLflow's own screens, framed: the second part is where in MLflow (`experiments/3/runs/abc`), written as one part.
    if (parts[0] === "ai" && parts[1] === "agents") return { screen: "agents", ws, id: parts[2] ?? null };
    if (parts[0] === "ai" && (parts[1] === "chat" || parts[1] === "tools" || parts[1] === "runs" || parts[1] === "settings" || parts[1] === "skills")) return { screen: "agents", ws, id: null, view: parts[1] };
    // MLflow is two places: its GenAI side belongs to Agents (`/ai/mlflow`), its model training side to Models (`/mlflow-view`).
    if (parts[0] === "ai" && parts[1] === "mlflow") return { screen: "mlflow-view", ws, to: parts[2] ?? "", genai: true };
    if (parts[0] === "dashboards") return { screen: "dashboards", ws, to: parts[1] ?? "" };
    if (parts[0] === "pipelines") {
      if (parts[1]) return { screen: "pipeline", ws, id: parts[1] };
      return { screen: "pipelines", ws };
    }
    if (parts[0] === "mlflow-view") return { screen: "mlflow-view", ws, to: parts[1] ?? "" };
    if (parts[0] === "mlflow") {
      if (parts[1] === "experiments" && parts[2]) return { screen: "mlflow-experiment", ws, id: parts[2] };
      if (parts[1] === "prompts" && parts[2]) return { screen: "mlflow-prompt", ws, id: parts[2] };
      if (parts[1] === "models" && parts[2]) return { screen: "mlflow-model", ws, id: parts[2] };
    }
    if (parts[0] === "settings") return { screen: "settings", ws, tab: SETTINGS_TABS.find((t) => t === parts[1]) ?? "members" };
    if (parts[0] === "sql" || parts[0] === "queries" || parts[0] === "history") return { screen: "dashboards", ws, to: "sqllab/" };
    if (parts[0] === "runs") {
      if (parts[1]) return { screen: "run", ws, id: parts[1] };
      return { screen: "runs", ws };
    }
    if (parts[0] === "gateway") return { screen: "gateway", ws };
    if (parts[0] === "experiments") return { screen: "experiments", ws };
    if (parts[0] === "models") return { screen: "models", ws };
    if (parts[0] === "prompts") return { screen: "prompts", ws };
    if (parts[0] === "serving") return { screen: "serving", ws, id: parts[1] ?? null };
    if (parts[0] === "features") return { screen: "features", ws, id: parts[1] ?? null };
    if (parts[0] === "knowledge") return { screen: "knowledge", ws, id: parts[1] ?? null };
    if (parts[0] === "workflows") {
      if (parts[1] === "approvals") return { screen: "workflows", ws, id: null, tab: "approvals", run: null };
      const tab = parts[2] === "runs" || parts[2] === "versions" || parts[2] === "triggers" ? parts[2] : "steps";
      return { screen: "workflows", ws, id: parts[1] ?? null, tab: parts[1] ? tab : "steps", run: tab === "runs" ? (parts[3] ?? null) : null };
    }
    if (parts[0] === "compute") return { screen: "compute", ws };
    if (parts[0] === "alerts") {
      if (parts[1] === "new") return { screen: "alert-new", ws };
      if (parts[1]) return { screen: "alert", ws, id: parts[1] };
      return { screen: "alerts", ws };
    }
    if (parts[0] === "catalog") return { screen: "catalog", ws, id: parts[1] && WS.test(parts[1]) ? parts[1] : null };
    return { screen: "files", ws };
  }
  if (parts[0] === "account" && parts[1]) {
    const tab = TABS.find((t) => t === parts[2]);
    return { screen: "account", org: parts[1], tab: tab ?? "workspaces" };
  }
  return { screen: "home" };
}

export function hrefOf(r: Route): string {
  switch (r.screen) {
    case "agents":
      return r.view ? `/ai/${r.view}` : `/ai/agents${r.id ? `/${encodeURIComponent(r.id)}` : ""}`;
    case "home":
      return "/";
    case "files":
      return "/";
    case "catalog":
      return `/catalog${r.id ? `/${r.id}` : ""}`;
    case "mlflow-experiment":
      return `/mlflow/experiments/${encodeURIComponent(r.id)}`;
    case "dashboards":
      return `/dashboards/${encodeURIComponent(r.to)}`;
    case "pipelines":
      return "/pipelines";
    case "pipeline":
      return `/pipelines/${encodeURIComponent(r.id)}`;
    case "mlflow-view":
      return `${r.genai ? "/ai/mlflow" : "/mlflow-view"}/${encodeURIComponent(r.to)}`;
    case "mlflow-prompt":
      return `/mlflow/prompts/${encodeURIComponent(r.id)}`;
    case "mlflow-model":
      return `/mlflow/models/${encodeURIComponent(r.id)}`;
    case "settings":
      return r.tab === "members" ? "/settings" : `/settings/${r.tab}`;
    case "runs":
      return "/runs";
    case "gateway":
      return "/gateway";
    case "experiments":
      return "/experiments";
    case "models":
      return "/models";
    case "prompts":
      return "/prompts";
    case "run":
      return `/runs/${encodeURIComponent(r.id)}`;
    case "serving":
      return `/serving${r.id ? `/${encodeURIComponent(r.id)}` : ""}`;
    case "features":
      return `/features${r.id ? `/${encodeURIComponent(r.id)}` : ""}`;
    case "knowledge":
      return `/knowledge${r.id ? `/${encodeURIComponent(r.id)}` : ""}`;
    case "workflows": {
      if (!r.id) return r.tab === "approvals" ? "/workflows/approvals" : "/workflows";
      const base = `/workflows/${encodeURIComponent(r.id)}`;
      if (r.tab === "runs") return r.run ? `${base}/runs/${encodeURIComponent(r.run)}` : `${base}/runs`;
      return r.tab === "versions" || r.tab === "triggers" ? `${base}/${r.tab}` : base;
    }
    case "compute":
      return "/compute";
    case "alerts":
      return "/alerts";
    case "alert":
      return `/alerts/${encodeURIComponent(r.id)}`;
    case "alert-new":
      return "/alerts/new";
    case "account":
      return `/account/${encodeURIComponent(r.org)}/${r.tab}`;
  }
}

/** Moves to a screen without reloading the page. */
export function go(r: Route | string): void {
  const to = typeof r === "string" ? r : hrefOf(r);
  if (to !== `${location.pathname}${location.search}${location.hash}`) {
    history.pushState(null, "", to);
    dispatchEvent(new PopStateEvent("popstate"));
  }
}

/** The click handler of a link: it moves without reloading, and still opens in a new tab when asked to. */
export const navigate = (to: Route) => (e: MouseEvent<HTMLElement>) => {
  if (e.metaKey || e.ctrlKey || e.shiftKey || e.button !== 0) return;
  e.preventDefault();
  go(to);
};

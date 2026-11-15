import type { Route } from "./route";

/** What a person is in a workspace: a predefined bundle of the places they may open (the server decides; this only hides what would be refused). */
export type WsRole = "viewer" | "analyst" | "user" | "admin";

export const ROLES: { value: WsRole; label: string; blurb: string }[] = [
  { value: "viewer", label: "Viewer", blurb: "Dashboards only, read only (clients, chatbots)" },
  { value: "analyst", label: "Analyst", blurb: "Viewer, plus the catalog, SQL and making dashboards" },
  { value: "user", label: "Engineer", blurb: "Everything but administering the workspace: jobs, pipelines, compute, AI/ML" },
  { value: "admin", label: "Admin", blurb: "Everything, and the workspace's people and settings" },
];

const OPEN: Record<WsRole, Route["screen"][] | "all"> = {
  viewer: ["dashboards"],
  analyst: ["dashboards", "catalog", "sql", "queries", "history"],
  user: "all",
  admin: "all",
};

export function mayOpen(role: WsRole | undefined, screen: Route["screen"]): boolean {
  const open = OPEN[role ?? "admin"];
  return open === "all" || open.includes(screen);
}

/** Where a role starts: the first place it may open. */
export function startOf(role: WsRole | undefined, ws: string): Route {
  return role === "viewer" ? { screen: "dashboards", ws, to: "" } : { screen: "files", ws };
}

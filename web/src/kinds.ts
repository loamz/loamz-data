import {
  Box,
  Database,
  Eye,
  FlaskConical,
  Folder,
  FolderTree,
  MessageSquareQuote,
  Table2,
  Sigma,
  Variable,
  Workflow,
  type LucideIcon,
} from "lucide-react";
import type { Kind } from "./api";

export const kindIcon: Record<Kind, LucideIcon> = {
  catalog: Database,
  schema: FolderTree,
  table: Table2,
  volume: Folder,
  view: Eye,
  experiment: FlaskConical,
  model: Box,
  prompt: MessageSquareQuote,
  function: Variable,
  pipeline: Workflow,
  feature_view: Sigma,
};

export const kindLabel: Record<Kind, string> = {
  catalog: "Catalog",
  schema: "Schema",
  table: "Table",
  volume: "Volume",
  view: "View",
  experiment: "Experiment",
  model: "Model",
  prompt: "Prompt",
  function: "Function",
  pipeline: "Pipeline",
  feature_view: "Feature view",
};

/** What a schema holds, grouped into categories. */
export const GROUPS: { label: string; kinds: Kind[] }[] = [
  { label: "Tables", kinds: ["table", "view"] },
  { label: "Volumes", kinds: ["volume"] },
  { label: "Experiments", kinds: ["experiment"] },
  { label: "Models", kinds: ["model"] },
  { label: "Prompts", kinds: ["prompt"] },
  { label: "Functions", kinds: ["function"] },
  { label: "Pipelines", kinds: ["pipeline"] },
  { label: "Feature views", kinds: ["feature_view"] },
];

export const privilegeLabel: Record<string, string> = {
  CREATE_CATALOG: "Create catalog",
  USE_CATALOG: "Use catalog",
  USE_SCHEMA: "Use schema",
  BROWSE: "Browse",
  CREATE_SCHEMA: "Create schema",
  CREATE_TABLE: "Create table",
  CREATE_VOLUME: "Create volume",
  CREATE_VIEW: "Create view",
  CREATE_EXPERIMENT: "Create experiment",
  CREATE_MODEL: "Create model",
  CREATE_PROMPT: "Create prompt",
  CREATE_FUNCTION: "Create function",
  CREATE_PIPELINE: "Create pipeline",
  CREATE_FEATURE_VIEW: "Create feature view",
  SELECT: "Select",
  MODIFY: "Modify",
  READ_VOLUME: "Read volume",
  WRITE_VOLUME: "Write volume",
  EXECUTE: "Execute",
  MANAGE: "Manage",
  ALL_PRIVILEGES: "All privileges",
};

export function getPrivilegeLabel(p: string): string {
  return (
    privilegeLabel[p] ??
    p.replace(/_/g, " ").toLowerCase().replace(/^\w/, (c) => c.toUpperCase())
  );
}

/** What can be made inside a given kind of thing (or at the top, `null`). */
export function childKinds(parent: Kind | null): Kind[] {
  if (parent === null) return ["catalog"];
  if (parent === "catalog") return ["schema"];
  if (parent === "schema") return ["volume", "table", "view"];
  return [];
}

export const canContain = (k: Kind) => childKinds(k).length > 0;

/** Same rule as the server: lower-case letters, digits and underscores, starting with a letter, 63 at most. */
export const validName = (n: string) => /^[a-z][a-z0-9_]{0,62}$/.test(n);

/** A person id from the sign-in service is a long UUID; show the start of it, keep the whole in a tooltip. */
export const shortId = (id: string) => (/^[0-9a-f]{8}-[0-9a-f-]{27}$/.test(id) ? id.slice(0, 8) : id);

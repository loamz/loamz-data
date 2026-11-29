import { Copy, ExternalLink, MoreHorizontal } from "lucide-react";
import React from "react";
import {
  Button,
  Menu,
  MenuContent,
  MenuItem,
  MenuTrigger,
  toast,
} from "@/design";
import * as api from "@/api";
import { ListPattern } from "@/components/ListPattern";
import { kindIcon, kindLabel } from "@/kinds";
import { useLoad } from "@/hooks";
import { go, type Route } from "@/route";
import { MlflowConnect } from "@/components/MlflowConnect";

export type AIListKind = "experiment" | "model" | "prompt";

const KIND_EMPTY_HINTS: Record<AIListKind, string> = {
  experiment: "No experiments yet. Experiments are made with the MLflow client.",
  model: "No models yet. Models are logged with the MLflow client.",
  prompt: "No prompts yet. Prompts are created with the MLflow client.",
};

export function KindList({
  ws,
  kind,
  me,
  title,
  hint,
  to,
}: {
  ws: string;
  kind: AIListKind;
  me?: api.Me;
  /** Another page over the same list: its name, its first line and where a row goes. */
  title?: string;
  hint?: string;
  to?: (item: api.SearchHit) => Route;
}) {
  const loadResult = useLoad(() => api.search(ws, { kind }), `${ws}-${kind}`);
  const items = loadResult.data ?? [];
  const Icon = kindIcon[kind];
  const singular = kindLabel[kind] ?? kind;
  const plural =
    kind === "experiment"
      ? "Experiments"
      : kind === "model"
      ? "Models"
      : kind === "prompt"
      ? "Prompts"
      : "Functions";

  const contextLine =
    kind === "experiment" || kind === "model" || kind === "prompt"
      ? `All ${plural.toLowerCase()} across this workspace's catalogs. Made with the MLflow client.`
      : `All ${plural.toLowerCase()} registered across this workspace's catalogs.`;

  return (
    <ListPattern<api.SearchHit>
      title={title ?? plural}
      icon={Icon}
      contextLine={hint ?? contextLine}
      items={items}
      loading={loadResult.loading}
      error={loadResult.error}
      getKey={(item) => item.id}
      getName={(item) => item.name}
      getHref={(item) =>
        to ? to(item)
        : kind === "experiment"
          ? { screen: "mlflow-experiment", ws, id: item.id }
          : kind === "model"
          ? { screen: "mlflow-model", ws, id: item.id }
          : kind === "prompt"
          ? { screen: "mlflow-prompt", ws, id: item.id }
          : { screen: "catalog", ws, id: item.id }
      }
      getIcon={() => Icon}
      getOwner={(item) => item.owner}
      getCreated={(item) => item.created_ms}
      mySubject={me?.subject}
      searchPlaceholder={`Filter ${plural.toLowerCase()} by name…`}
      emptyMessage={<MlflowConnect ws={ws} hint={KIND_EMPTY_HINTS[kind]} />}
      extraColumns={[
        {
          key: "path",
          header: "Location",
          width: "fill",
          cell: (item) => (
            <span className="truncate text-xs text-muted" title={item.path}>
              {item.path || "—"}
            </span>
          ),
        },
        {
          key: "tags",
          header: "Tags",
          cell: (item) => (
            <span className="text-xs text-muted">
              {item.tags && item.tags.length > 0 ? item.tags.join(", ") : "—"}
            </span>
          ),
        },
      ]}
      renderRowMenu={(item) => (
        <Menu>
          <MenuTrigger asChild>
            <Button
              variant="ghost"
              size="icon-sm"
              aria-label={`Actions for ${item.name}`}
              onClick={(e) => e.stopPropagation()}
            >
              <MoreHorizontal />
            </Button>
          </MenuTrigger>
          <MenuContent align="end" onClick={(e) => e.stopPropagation()}>
            <MenuItem
              onSelect={() => {
                go({ screen: "catalog", ws, id: item.id });
              }}
            >
              <ExternalLink className="size-4" /> Open in catalog
            </MenuItem>
            <MenuItem
              onSelect={() => {
                const url = `${window.location.origin}/catalog/${encodeURIComponent(item.id)}`;
                navigator.clipboard.writeText(url);
                toast.success("Link copied to clipboard");
              }}
            >
              <Copy className="size-4" /> Copy link
            </MenuItem>
          </MenuContent>
        </Menu>
      )}
    />
  );
}

import { FileCode2, MoreHorizontal, Pencil, Plus, Trash2 } from "lucide-react";
import React from "react";
import {
  Button,
  Menu,
  MenuContent,
  MenuItem,
  MenuTrigger,
  confirmAction,
  toast,
} from "@/design";
import * as api from "@/api";
import { ListPattern } from "@/components/ListPattern";
import { useLoad } from "@/hooks";
import { go } from "@/route";
import { blank, load, openSaved, save } from "@/sqlTabs";

/** The SQL people saved to come back to: your own, or everyone's for a workspace admin. */
export function Queries({ ws, me }: { ws: string; me?: api.Me }) {
  const list = useLoad(() => api.savedQueries(ws), ws);

  const handleNewQuery = () => {
    const state = load(ws);
    const t = blank(`Query ${state.tabs.length + 1}`);
    save(ws, { tabs: [...state.tabs, t], active: t.id });
    go({ screen: "sql", ws });
  };

  return (
    <ListPattern<api.SavedQuery>
      title="Queries"
      icon={FileCode2}
      contextLine="Your saved queries. Only you and workspace admins can see them."
      actions={
        <Button variant="primary" onClick={handleNewQuery}>
          <Plus /> New query
        </Button>
      }
      items={list.data ?? []}
      loading={list.loading}
      error={list.error}
      getKey={(q) => q.id}
      getName={(q) => q.name}
      getOwner={(q) => q.owner}
      getModified={(q) => q.updated_ms}
      mySubject={me?.subject}
      onOpen={(q) => openSaved(ws, q)}
      searchPlaceholder="Filter queries by name…"
      emptyMessage="Nothing saved yet. Write SQL in the editor and press Save."
      renderRowMenu={(q) => (
        <Menu>
          <MenuTrigger asChild>
            <Button
              variant="ghost"
              size="icon-sm"
              aria-label={`Actions for ${q.name}`}
              onClick={(e) => e.stopPropagation()}
            >
              <MoreHorizontal />
            </Button>
          </MenuTrigger>
          <MenuContent align="end" onClick={(e) => e.stopPropagation()}>
            <MenuItem onSelect={() => openSaved(ws, q)}>
              <Pencil className="size-4" /> Open
            </MenuItem>
            <MenuItem
              className="text-danger"
              onSelect={async () => {
                if (
                  !(await confirmAction({
                    title: `Delete ${q.name}?`,
                    description:
                      "The saved SQL is removed. Statements already run stay in the history.",
                    confirmLabel: "Delete",
                    danger: true,
                  }))
                )
                  return;
                try {
                  await api.deleteQuery(ws, q.id);
                  list.reload();
                  toast.success("Query deleted");
                } catch (e) {
                  toast.error("Could not delete it", (e as Error).message);
                }
              }}
            >
              <Trash2 className="size-4" /> Delete…
            </MenuItem>
          </MenuContent>
        </Menu>
      )}
    />
  );
}

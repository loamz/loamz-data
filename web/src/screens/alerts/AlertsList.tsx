import React from "react";
import { Bell, MoreHorizontal, Pause, Pencil, Play, PlayCircle, Plus, Trash2 } from "lucide-react";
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
import { formatAlertNotify } from "@/api";
import { ListPattern, type CustomColumn } from "@/components/ListPattern";
import { useLoad } from "@/hooks";
import { go } from "@/route";
import { when } from "@/format";
import { AlertStateDot, alertStateLabels, formatCadence } from "@/components/alerts/AlertBits";

export function AlertsList({ ws, me }: { ws: string; me?: api.Me }) {
  const list = useLoad(() => api.listAlerts(ws), ws);

  const extraColumns: CustomColumn<api.Alert>[] = [
    {
      key: "status",
      header: "Status",
      sortable: true,
      sortValue: (a) => (a.state === "paused" ? "paused" : a.last_state ?? "pending"),
      cell: (a) => (
        <span className="inline-flex items-center gap-1.5">
          <AlertStateDot state={a.state} lastState={a.last_state} />
          <span className="text-xs">
            {a.state === "paused" ? "Paused" : a.last_state ? alertStateLabels[a.last_state] : "Pending"}
          </span>
        </span>
      ),
    },
    {
      key: "last_checked",
      header: "Last checked",
      sortable: true,
      sortValue: (a) => a.last_checked_ms ?? 0,
      cell: (a) => (
        <span className="text-xs text-muted">
          {a.last_checked_ms ? when(a.last_checked_ms) : "Never"}
        </span>
      ),
    },
    {
      key: "schedule",
      header: "Schedule",
      cell: (a) => (
        <span className="text-xs text-muted">
          {formatCadence(a.cadence_kind, a.cadence)}
        </span>
      ),
    },
    {
      key: "notify",
      header: "Notifications",
      cell: (a) => (
        <span
          className="block max-w-xs truncate text-xs text-muted"
          title={formatAlertNotify(a.notify)}
        >
          {formatAlertNotify(a.notify)}
        </span>
      ),
    },
  ];

  const handleRunNow = async (a: api.Alert) => {
    try {
      const res = await api.checkAlert(ws, a.id);
      list.reload();
      if (res.verdict === "triggered") {
        toast.info(`Alert "${a.name}" triggered`, `Condition met with value: ${res.value ?? "n/a"}`);
      } else if (res.verdict === "ok") {
        toast.success(`Alert "${a.name}" evaluated OK`, `Condition not met (value: ${res.value ?? "n/a"})`);
      } else {
        toast.error(`Alert "${a.name}" evaluation error`, res.error ?? "Query failed");
      }
    } catch (e) {
      toast.error("Could not run alert", (e as Error).message);
    }
  };

  const handleTogglePause = async (a: api.Alert) => {
    try {
      if (a.state === "paused") {
        await api.resumeAlert(ws, a.id);
        toast.success(`Resumed alert "${a.name}"`);
      } else {
        await api.pauseAlert(ws, a.id);
        toast.success(`Paused alert "${a.name}"`);
      }
      list.reload();
    } catch (e) {
      toast.error("Could not change alert state", (e as Error).message);
    }
  };

  return (
    <ListPattern<api.Alert>
      title="Alerts"
      icon={Bell}
      contextLine="Monitor queries on schedule and notify when conditions are met."
      actions={
        <Button variant="primary" onClick={() => go({ screen: "alert-new", ws })}>
          <Plus /> New alert
        </Button>
      }
      items={list.data ?? []}
      loading={list.loading}
      error={list.error}
      getKey={(a) => a.id}
      getName={(a) => a.name}
      getOwner={(a) => a.owner}
      getModified={(a) => a.updated_ms}
      mySubject={me?.subject}
      getHref={(a) => ({ screen: "alert", ws, id: a.id })}
      extraColumns={extraColumns}
      searchPlaceholder="Filter alerts by name…"
      emptyMessage="No alerts set up yet. Create an alert to monitor queries on schedule."
      renderRowMenu={(a) => (
        <Menu>
          <MenuTrigger asChild>
            <Button
              variant="ghost"
              size="icon-sm"
              aria-label={`Actions for ${a.name}`}
              onClick={(e) => e.stopPropagation()}
            >
              <MoreHorizontal />
            </Button>
          </MenuTrigger>
          <MenuContent align="end" onClick={(e) => e.stopPropagation()}>
            <MenuItem onSelect={() => handleRunNow(a)}>
              <Play className="size-4" /> Run now
            </MenuItem>
            <MenuItem onSelect={() => handleTogglePause(a)}>
              {a.state === "paused" ? (
                <>
                  <PlayCircle className="size-4" /> Resume
                </>
              ) : (
                <>
                  <Pause className="size-4" /> Pause
                </>
              )}
            </MenuItem>
            <MenuItem onSelect={() => go({ screen: "alert", ws, id: a.id })}>
              <Pencil className="size-4" /> Edit
            </MenuItem>
            <MenuItem
              className="text-danger"
              onSelect={async () => {
                if (
                  !(await confirmAction({
                    title: `Delete alert "${a.name}"?`,
                    description: "The alert and its check history will be permanently removed.",
                    confirmLabel: "Delete",
                    danger: true,
                  }))
                )
                  return;
                try {
                  await api.deleteAlert(ws, a.id);
                  list.reload();
                  toast.success("Alert deleted");
                } catch (e) {
                  toast.error("Could not delete alert", (e as Error).message);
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

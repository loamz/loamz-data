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

function isAlertOwner(alert: api.Alert, me?: api.Me | null): boolean {
  if (!me) return false;
  return alert.owner === me.subject || alert.owner === `user:${me.subject}`;
}

function verdictOf(raw?: api.AlertVerdict | "" | null): api.AlertVerdict | null {
  if (raw === "ok" || raw === "triggered" || raw === "error") return raw;
  return null;
}

export function AlertsList({ ws, me }: { ws: string; me?: api.Me }) {
  const list = useLoad(() => api.listAlerts(ws), ws);
  const wsLoad = useLoad(() => api.workspace(ws).catch(() => null), ws);
  const isAdmin = Boolean(wsLoad.data?.admin);

  const extraColumns: CustomColumn<api.Alert>[] = [
    {
      key: "status",
      header: "Status",
      sortable: true,
      sortValue: (a) => (a.state === "paused" ? "paused" : verdictOf(a.last_state) ?? "pending"),
      cell: (a) => {
        const verdict = verdictOf(a.last_state);
        return (
          <span className="inline-flex items-center gap-1.5">
            <AlertStateDot state={a.state} lastState={verdict} />
            <span className="text-xs">
              {a.state === "paused"
                ? "Paused"
                : a.redacted
                ? "Redacted"
                : verdict
                ? alertStateLabels[verdict]
                : "Pending"}
            </span>
          </span>
        );
      },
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
      const verdict = verdictOf(res.last_state);
      if (verdict === "triggered") {
        toast.info(`Alert "${a.name}" triggered`, `Condition met with value: ${res.last_value ?? "n/a"}`);
      } else if (verdict === "ok") {
        toast.success(`Alert "${a.name}" evaluated OK`, `Condition not met (value: ${res.last_value ?? "n/a"})`);
      } else {
        toast.error(`Alert "${a.name}" evaluation error`, res.last_error || "Query failed");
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
      renderRowMenu={(a) => {
        const owner = isAlertOwner(a, me);
        const canPause = a.state !== "paused" && (owner || isAdmin);
        const canResume = a.state === "paused" && owner;
        const canDelete = owner || isAdmin;
        if (!owner && !canPause && !canDelete) return null;

        return (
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
              {owner && (
                <MenuItem onSelect={() => void handleRunNow(a)}>
                  <Play /> Run now
                </MenuItem>
              )}
              {canPause && (
                <MenuItem onSelect={() => void handleTogglePause(a)}>
                  <Pause /> Pause
                </MenuItem>
              )}
              {canResume && (
                <MenuItem onSelect={() => void handleTogglePause(a)}>
                  <PlayCircle /> Resume
                </MenuItem>
              )}
              {owner && (
                <MenuItem onSelect={() => go({ screen: "alert", ws, id: a.id })}>
                  <Pencil /> Edit
                </MenuItem>
              )}
              {canDelete && (
                <MenuItem
                  className="text-danger"
                  onSelect={async () => {
                    if (
                      !(await confirmAction({
                        title: `Delete alert "${a.name}"?`,
                        description: "The alert and all its history will be permanently deleted.",
                        confirmLabel: "Delete",
                        danger: true,
                      }))
                    )
                      return;
                    try {
                      await api.deleteAlert(ws, a.id);
                      toast.success("Alert deleted");
                      list.reload();
                    } catch (e) {
                      toast.error("Could not delete alert", (e as Error).message);
                    }
                  }}
                >
                  <Trash2 /> Delete
                </MenuItem>
              )}
            </MenuContent>
          </Menu>
        );
      }}
    />
  );
}

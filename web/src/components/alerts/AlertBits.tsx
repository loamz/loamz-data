import React from "react";
import { Badge, cn } from "@/design";
import type { AlertState, AlertVerdict, AlertCondition, AlertNotify } from "@/api";
import { cadenceToEnglish, cronToEnglish } from "@/cron";

export const alertStateLabels: Record<AlertVerdict, string> = {
  ok: "OK",
  triggered: "Triggered",
  error: "Error",
};

/** Visual dot indicating alert health: ok = green, triggered/error = red, paused = grey, untested = neutral */
export function AlertStateDot({
  state,
  lastState,
  className,
}: {
  state: AlertState;
  lastState: AlertVerdict | "" | null | undefined;
  className?: string;
}) {
  if (state === "paused") {
    return (
      <span
        role="img"
        aria-label="Paused"
        title="Paused"
        className={cn("inline-block size-2.5 shrink-0 rounded-full bg-muted/50", className)}
      />
    );
  }

  let color = "bg-muted/60";
  let label = "Pending check";
  if (lastState === "ok") {
    color = "bg-success";
    label = "OK";
  } else if (lastState === "triggered") {
    color = "bg-danger";
    label = "Triggered";
  } else if (lastState === "error") {
    color = "bg-danger";
    label = "Error";
  }

  return (
    <span
      role="img"
      aria-label={label}
      title={label}
      className={cn("inline-block size-2.5 shrink-0 rounded-full", color, className)}
    />
  );
}

export function AlertVerdictBadge({
  verdict,
  state,
}: {
  verdict: AlertVerdict | "" | null | undefined;
  state?: AlertState;
}) {
  if (state === "paused") {
    return <Badge tone="neutral">Paused</Badge>;
  }
  if (!verdict) {
    return <Badge tone="neutral">Untested</Badge>;
  }
  if (verdict === "ok") {
    return <Badge tone="success">OK</Badge>;
  }
  if (verdict === "triggered") {
    return <Badge tone="danger">Triggered</Badge>;
  }
  return <Badge tone="danger">Error</Badge>;
}

export function formatCondition(condition: AlertCondition): string {
  if (condition.op === "rows_exist") return "Query returns rows";
  if (condition.op === "no_rows") return "Query returns no rows";
  const col = condition.column ? condition.column : "first column";
  return `${col} ${condition.op} ${condition.value ?? ""}`;
}

export function formatCadence(kind: "cron" | "interval", cadence: string): string {
  try {
    return cadenceToEnglish(kind, cadence);
  } catch {
    return cadence;
  }
}

import React, { useState } from "react";
import { Input, Select } from "@/design";
import type { AlertNotify } from "@/api";
import { formatAlertNotify } from "@/api";

type NotifyMode = "webhook" | "email" | "both";

export function AlertNotifyEditor({
  notify,
  onChange,
}: {
  notify: AlertNotify;
  onChange: (n: AlertNotify) => void;
}) {
  const [mode, setMode] = useState<NotifyMode>(notify.kind);
  const [webhookRef, setWebhookRef] = useState<string>(
    notify.kind === "webhook" || notify.kind === "both" ? notify.ref : "loamz-data/hooks#team"
  );
  const [emailsText, setEmailsText] = useState<string>(
    notify.kind === "email" || notify.kind === "both" ? notify.to.join(", ") : ""
  );

  const updateNotify = (newMode: NotifyMode, ref: string, text: string) => {
    const emails = text
      .split(/[,;\s]+/)
      .map((s) => s.trim())
      .filter(Boolean);

    if (newMode === "webhook") {
      onChange({ kind: "webhook", ref });
    } else if (newMode === "email") {
      onChange({ kind: "email", to: emails.length > 0 ? emails : ["alerts@example.com"] });
    } else {
      onChange({
        kind: "both",
        ref,
        to: emails.length > 0 ? emails : ["alerts@example.com"],
      });
    }
  };

  const handleModeChange = (newMode: NotifyMode) => {
    setMode(newMode);
    updateNotify(newMode, webhookRef, emailsText);
  };

  const handleWebhookChange = (val: string) => {
    setWebhookRef(val);
    updateNotify(mode, val, emailsText);
  };

  const handleEmailsChange = (val: string) => {
    setEmailsText(val);
    updateNotify(mode, webhookRef, val);
  };

  return (
    <div className="space-y-3 rounded-lg border border-border bg-card p-3">
      <div className="flex flex-col gap-1">
        <span className="text-xs font-medium text-foreground">Notification channels</span>
        <span className="text-2xs text-muted">
          Notifications are delivered on state change (e.g. from OK to Triggered).
        </span>
      </div>

      <div className="grid gap-3 sm:grid-cols-2">
        <label className="block space-y-1.5">
          <span className="text-xs font-medium text-foreground">Delivery method</span>
          <Select
            aria-label="Delivery method"
            value={mode}
            onValueChange={(v) => handleModeChange(v as NotifyMode)}
            options={[
              { value: "webhook", label: "Webhook only" },
              { value: "email", label: "Email only" },
              { value: "both", label: "Both webhook and email" },
            ]}
          />
        </label>

        {(mode === "webhook" || mode === "both") && (
          <label className="block space-y-1.5">
            <span className="text-xs font-medium text-foreground">Webhook secret reference</span>
            <Input
              value={webhookRef}
              onChange={(e) => handleWebhookChange(e.target.value)}
              placeholder="e.g. loamz-data/hooks#team"
              spellCheck={false}
            />
          </label>
        )}

        {(mode === "email" || mode === "both") && (
          <label className="block space-y-1.5 sm:col-span-2">
            <span className="text-xs font-medium text-foreground">Email addresses</span>
            <Input
              value={emailsText}
              onChange={(e) => handleEmailsChange(e.target.value)}
              placeholder="e.g. oncall@example.com, team@example.com"
              spellCheck={false}
            />
            <span className="block text-2xs text-muted">Separate multiple addresses with commas.</span>
          </label>
        )}
      </div>

      <div className="rounded border border-border/60 bg-background/50 px-3 py-2 text-xs text-muted">
        <span className="font-medium text-foreground">Notify summary: </span>
        <span>{formatAlertNotify(notify)}</span>
      </div>
    </div>
  );
}

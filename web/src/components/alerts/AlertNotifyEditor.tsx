import React, { useEffect, useState } from "react";
import { Input, Select } from "@/design";
import type { AlertNotify } from "@/api";
import { formatAlertNotify } from "@/api";

type NotifyMode = "webhook" | "email";

export function AlertNotifyEditor({
  ws,
  notify,
  onChange,
  disabled = false,
}: {
  ws?: string;
  notify: AlertNotify;
  onChange: (n: AlertNotify) => void;
  disabled?: boolean;
}) {
  const defaultRef = ws ? `webhooks/${ws}/hooks#url` : "webhooks/<workspace>/hooks#url";
  const [mode, setMode] = useState<NotifyMode>(notify.kind);
  const [webhookRef, setWebhookRef] = useState<string>(
    notify.kind === "webhook" ? notify.ref : defaultRef,
  );
  const [emailsText, setEmailsText] = useState<string>(
    notify.kind === "email" ? notify.to.join(", ") : "",
  );

  useEffect(() => {
    setMode(notify.kind);
    if (notify.kind === "webhook") setWebhookRef(notify.ref);
    if (notify.kind === "email") setEmailsText(notify.to.join(", "));
  }, [notify]);

  const updateNotify = (newMode: NotifyMode, ref: string, text: string) => {
    const emails = text
      .split(/[,;\s]+/)
      .map((s) => s.trim())
      .filter(Boolean);

    if (newMode === "webhook") {
      onChange({ kind: "webhook", ref });
    } else {
      onChange({ kind: "email", to: emails.length > 0 ? emails : ["alerts@example.com"] });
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
            disabled={disabled}
            onValueChange={(v) => handleModeChange(v as NotifyMode)}
            options={[
              { value: "webhook", label: "Webhook" },
              { value: "email", label: "Email" },
            ]}
          />
        </label>

        {mode === "webhook" && (
          <label className="block space-y-1.5">
            <span className="text-xs font-medium text-foreground">Webhook secret reference</span>
            <Input
              value={webhookRef}
              disabled={disabled}
              onChange={(e) => handleWebhookChange(e.target.value)}
              placeholder={defaultRef}
              spellCheck={false}
            />
            <span className="block text-2xs text-muted">
              Format: webhooks/&lt;workspace id&gt;/&lt;name&gt;#&lt;key&gt;
            </span>
          </label>
        )}

        {mode === "email" && (
          <label className="block space-y-1.5 sm:col-span-2">
            <span className="text-xs font-medium text-foreground">Email addresses</span>
            <Input
              value={emailsText}
              disabled={disabled}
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

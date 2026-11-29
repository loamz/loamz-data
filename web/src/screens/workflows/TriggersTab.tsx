import { CalendarClock, Copy, Pause, Play, Plus, Trash2, Webhook, Zap } from "lucide-react";
import { useState } from "react";
import { Badge, Button, Checkbox, Dialog, DialogContent, DialogFooter, Input, Select, confirmAction, toast } from "@/design";
import { when } from "@/format";
import { createTrigger, deleteTrigger, listTriggers, setTriggerStatus, type DataEventKind, type Trigger, type When, type Workflow } from "@/workflows";
import { messageOf, ms, useData } from "./use";

const EVENTS: { value: DataEventKind; label: string }[] = [
  { value: "file.arrived", label: "A file arrives" },
  { value: "table.committed", label: "A table changes" },
  { value: "run.succeeded", label: "A run succeeds" },
  { value: "run.failed", label: "A run fails" },
];
const icon = { schedule: CalendarClock, webhook: Webhook, data_event: Zap } as const;

function describe(w: When): string {
  if (w.kind === "webhook") return "When its web address is called";
  if (w.kind === "data_event") return `${w.events.map((e) => EVENTS.find((x) => x.value === e)?.label ?? e).join(", ")}${w.subject ? ` (${w.subject})` : ""}`;
  return w.cron ? `On the schedule ${w.cron} (${w.timezone})` : `Every ${Math.round((w.interval_seconds ?? 0) / 60)} min`;
}

/** What starts this workflow without a person: a schedule, a call to a web address, or something that happened in Loamz Data. */
export function TriggersTab({ base, w }: { base: string; w: Workflow }) {
  const triggers = useData(() => listTriggers(base, w.id), `${base}-${w.id}-triggers`);
  const [adding, setAdding] = useState(false);
  const [made, setMade] = useState<Trigger | null>(null);
  const act = async (what: () => Promise<unknown>, done: string) => {
    try {
      await what();
      toast.success(done);
      triggers.reload();
    } catch (e) {
      toast.error(messageOf(e));
    }
  };
  if (triggers.loading && !triggers.data) return <p className="text-sm text-muted">Loading…</p>;
  if (triggers.error && !triggers.data) return <p className="text-sm text-danger" role="alert">{messageOf(triggers.error)}</p>;
  const items = triggers.data ?? [];

  return (
    <div className="space-y-3">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <p className="text-sm text-muted">{w.published_version ? "Triggers start the published version." : "Publish the workflow first: a trigger starts a published version."}</p>
        <Button variant="secondary" disabled={!w.published_version} onClick={() => setAdding(true)}><Plus /> Add trigger</Button>
      </div>
      {items.length > 0 && (
        <ul className="divide-y divide-border rounded-lg border border-border">
          {items.map((t) => {
            const Icon = icon[t.when.kind];
            return (
              <li key={t.id} className="flex flex-wrap items-center gap-3 px-4 py-3">
                <Icon className="size-4 shrink-0 text-muted" aria-hidden />
                <div className="min-w-0 basis-full sm:flex-1 sm:basis-0">
                  <p className="truncate text-sm font-medium">{t.name}</p>
                  <p className="text-xs text-muted">
                    {describe(t.when)}
                    {t.next_run_at ? ` · next ${new Date(ms(t.next_run_at)).toLocaleString()}` : ""}
                    {t.last_fired_at ? ` · last ${when(ms(t.last_fired_at))}` : ""}
                  </p>
                  {t.last_error && <p className="text-xs text-danger">{t.last_error}</p>}
                </div>
                <Badge tone={t.status === "active" ? "success" : "warning"}>{t.status === "active" ? "Active" : "Paused"}</Badge>
                <Button variant="ghost" size="icon-sm" aria-label={t.status === "active" ? `Pause ${t.name}` : `Resume ${t.name}`} onClick={() => void act(() => setTriggerStatus(base, t.id, t.status === "active" ? "paused" : "active"), t.status === "active" ? "Paused." : "Resumed.")}>
                  {t.status === "active" ? <Pause /> : <Play />}
                </Button>
                <Button
                  variant="danger"
                  size="icon-sm"
                  aria-label={`Delete ${t.name}`}
                  onClick={() => void (async () => {
                    if (await confirmAction({ title: `Delete “${t.name}”?`, confirmLabel: "Delete", danger: true })) await act(() => deleteTrigger(base, t.id), "Deleted.");
                  })()}
                >
                  <Trash2 />
                </Button>
              </li>
            );
          })}
        </ul>
      )}
      <AddTrigger base={base} w={w} open={adding} onClose={() => setAdding(false)} onMade={(t) => { setAdding(false); if (t.webhook_secret) setMade(t); triggers.reload(); }} />
      <Dialog open={!!made} onOpenChange={(o) => !o && setMade(null)}>
        <DialogContent title="Copy the secret now" description="It is shown this once. Send it in the X-Webhook-Secret header.">
          {made && (
            <div className="space-y-2">
              {[["Address", `${base.startsWith("/") ? location.origin + base : base}${made.webhook_path ?? ""}`], ["Secret", made.webhook_secret ?? ""]].map(([label, value]) => (
                <div key={label} className="space-y-1">
                  <p className="text-xs font-medium">{label}</p>
                  <div className="flex gap-2">
                    <Input readOnly value={value} className="font-mono text-xs" />
                    <Button variant="secondary" size="icon" aria-label={`Copy ${label}`} onClick={() => void navigator.clipboard.writeText(value ?? "").then(() => toast.success("Copied."))}><Copy /></Button>
                  </div>
                </div>
              ))}
            </div>
          )}
          <DialogFooter><Button variant="primary" onClick={() => setMade(null)}>Done</Button></DialogFooter>
        </DialogContent>
      </Dialog>
    </div>
  );
}

function AddTrigger({ base, w, open, onClose, onMade }: { base: string; w: Workflow; open: boolean; onClose: () => void; onMade: (t: Trigger) => void }) {
  const [kind, setKind] = useState<When["kind"]>("schedule");
  const [name, setName] = useState("");
  const [cron, setCron] = useState("0 6 * * *");
  const [zone, setZone] = useState(Intl.DateTimeFormat().resolvedOptions().timeZone || "UTC");
  const [events, setEvents] = useState<DataEventKind[]>(["file.arrived"]);
  const [subject, setSubject] = useState("");
  const [token, setToken] = useState("");
  const [perDay, setPerDay] = useState(24);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const create = async () => {
    setBusy(true);
    setError("");
    try {
      const trigger: When = kind === "schedule" ? { kind, cron: cron.trim(), timezone: zone.trim() } : kind === "webhook" ? { kind } : { kind, events, subject: subject.trim() };
      const t = await createTrigger(base, { name: name.trim(), workflow_id: w.id, when: trigger, principal_token: token.trim(), max_runs_per_day: perDay });
      setName("");
      setToken("");
      onMade(t);
    } catch (e) {
      setError(messageOf(e));
    } finally {
      setBusy(false);
    }
  };
  return (
    <Dialog open={open} onOpenChange={(o) => !o && onClose()}>
      <DialogContent title="Add trigger" description={w.name}>
        <div className="space-y-3">
          <label className="block space-y-1"><span className="text-xs font-medium">Name</span><Input value={name} maxLength={80} onChange={(e) => setName(e.target.value)} /></label>
          <label className="block space-y-1">
            <span className="text-xs font-medium">Starts it</span>
            <Select value={kind} onValueChange={(v) => setKind(v as When["kind"])} options={[{ value: "schedule", label: "A schedule" }, { value: "webhook", label: "A call to a web address" }, { value: "data_event", label: "Something in Loamz Data" }]} />
          </label>
          {kind === "schedule" && (
            <div className="flex gap-2">
              <label className="block flex-1 space-y-1"><span className="text-xs font-medium">Cron</span><Input value={cron} className="font-mono" onChange={(e) => setCron(e.target.value)} /></label>
              <label className="block flex-1 space-y-1"><span className="text-xs font-medium">Time zone</span><Input value={zone} onChange={(e) => setZone(e.target.value)} /></label>
            </div>
          )}
          {kind === "data_event" && (
            <>
              <fieldset className="space-y-1">
                <legend className="text-xs font-medium">When</legend>
                {EVENTS.map((e) => <Checkbox key={e.value} label={e.label} checked={events.includes(e.value)} onChange={(c) => setEvents(c.target.checked ? [...events, e.value] : events.filter((x) => x !== e.value))} />)}
              </fieldset>
              <label className="block space-y-1"><span className="text-xs font-medium">Only for (optional)</span><Input value={subject} placeholder="catalog.schema.table" onChange={(e) => setSubject(e.target.value)} /></label>
            </>
          )}
          {kind !== "schedule" && <p className="text-2xs text-muted">To read what happened, give the workflow a parameter named “event” and use it in a step.</p>}
          <label className="block space-y-1">
            <span className="text-xs font-medium">Service principal token</span>
            <Input type="password" autoComplete="off" value={token} placeholder="lsp_…" onChange={(e) => setToken(e.target.value)} />
            <span className="block text-2xs text-muted">Runs started by this trigger act as that principal, never as you. Make one under Settings → Service principals.</span>
          </label>
          <label className="block space-y-1"><span className="text-xs font-medium">At most, runs a day</span><Input type="number" min={1} max={500} value={perDay} onChange={(e) => setPerDay(Math.min(500, Math.max(1, Number(e.target.value) || 1)))} /></label>
          {error && <p className="text-xs text-danger" role="alert">{error}</p>}
        </div>
        <DialogFooter>
          <Button variant="ghost" onClick={onClose}>Cancel</Button>
          <Button variant="primary" disabled={busy || !name.trim() || !token.startsWith("lsp_") || (kind === "data_event" && !events.length)} onClick={() => void create()}>Add</Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}

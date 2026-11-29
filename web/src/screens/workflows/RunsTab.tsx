import { Ban, Check, Play, X } from "lucide-react";
import { Principal } from "@/components/Principal";
import { useState } from "react";
import { Badge, Button, Input, confirmAction, toast } from "@/design";
import { WorkflowGraph, type Mark } from "@/components/workflows/WorkflowGraph";
import { when } from "@/format";
import { go } from "@/route";
import { cancelRun, decide, getRun, listRuns, resumeRun, type RunDetail, type Version, type Workflow } from "@/workflows";
import { causeLabel, isLive, runLabel, runTone } from "./model";
import { messageOf, ms, useData } from "./use";

const short = (id: string) => id.replace(/^run[_-]?/i, "").slice(0, 8);

export function RunsTab({ base, ws, w, run, definitions, names }: { base: string; ws: string; w: Workflow; run: string | null; definitions: Version[]; names: Record<string, string> }) {
  if (run) return <RunView base={base} ws={ws} w={w} run={run} definitions={definitions} names={names} />;
  return <RunList base={base} ws={ws} w={w} />;
}

function RunList({ base, ws, w }: { base: string; ws: string; w: Workflow }) {
  const runs = useData(() => listRuns(base, w.id), `${base}-${w.id}-runs`, 4000);
  if (runs.loading && !runs.data) return <p className="text-sm text-muted">Loading…</p>;
  if (runs.error && !runs.data) return <p className="text-sm text-danger" role="alert">{messageOf(runs.error)}</p>;
  if (!runs.data?.length) return <p className="text-sm text-muted">No runs yet. Press Run to start one.</p>;
  return (
    <table className="w-full text-left text-sm">
      <thead className="text-muted"><tr><th className="p-2 font-medium">Started</th><th className="p-2 font-medium">Run</th><th className="p-2 font-medium">Version</th><th className="p-2 font-medium">Trigger</th><th className="p-2 font-medium">State</th></tr></thead>
      <tbody>
        {runs.data.map((r) => (
          <tr key={r.run_id} className="h-10 cursor-pointer border-t border-border hover:bg-card-hover" onClick={() => go({ screen: "workflows", ws, id: w.id, tab: "runs", run: r.run_id })}>
            <td className="p-2" title={new Date(ms(r.started_at)).toLocaleString()}>{when(ms(r.started_at))}</td>
            <td className="p-2 font-mono text-xs text-muted">{short(r.run_id)}</td>
            <td className="p-2 tabular-nums text-muted">{r.version ? `v${r.version}` : "draft"}</td>
            <td className="p-2 text-muted">{causeLabel(r.cause)}</td>
            <td className="p-2"><Badge tone={runTone[r.status]}>{runLabel[r.status]}</Badge></td>
          </tr>
        ))}
      </tbody>
    </table>
  );
}

function RunView({ base, ws, w, run, definitions, names }: { base: string; ws: string; w: Workflow; run: string; definitions: Version[]; names: Record<string, string> }) {
  const detail = useData(() => getRun(base, run), `${base}-${run}`, 2000);
  const d = detail.data;
  const [selected, setSelected] = useState<string | null>(null);
  const [comment, setComment] = useState("");
  const back = () => go({ screen: "workflows", ws, id: w.id, tab: "runs", run: null });
  if (!d) return <div className="space-y-2"><Button variant="ghost" onClick={back}>← All runs</Button>{detail.loading ? <p className="text-sm text-muted">Loading…</p> : <p className="text-sm text-danger" role="alert">{messageOf(detail.error)}</p>}</div>;

  const definition = (d.version ? definitions.find((v) => v.version === d.version)?.definition : undefined) ?? w.draft;
  const marks = marksOf(d, definition.steps);
  const chosen = selected ?? definition.steps.find((s) => marks[s.id] === "failed" || marks[s.id] === "waiting")?.id ?? null;
  const outcome = chosen ? d.steps[chosen] : undefined;
  const waiting = d.pending.filter((p) => p.step === chosen);

  const answer = async (step: string, approved: boolean) => {
    try {
      await decide(base, d.run_id, step, approved, comment);
      toast.success(approved ? "Approved." : "Rejected.");
      setComment("");
      detail.reload();
    } catch (e) {
      toast.error(messageOf(e));
    }
  };

  return (
    <div className="space-y-4">
      <div className="flex flex-wrap items-center gap-3">
        <Button variant="ghost" onClick={back}>← All runs</Button>
        <Badge tone={runTone[d.status]}>{d.pending.length ? "Waiting for approval" : runLabel[d.status]}</Badge>
        <span className="text-sm text-muted" title={new Date(ms(d.started_at)).toLocaleString()}>Run {short(d.run_id)} · {d.version ? `version ${d.version}` : "draft"} · {causeLabel(d.cause)} · {when(ms(d.started_at))}</span>
        <span className="flex-1" />
        {d.status === "needs_owner" && (
          <Button
            variant="primary"
            title="The server restarted. Resuming runs the rest as you, with your sign-in from now."
            onClick={() => void resumeRun(base, d.run_id).then(() => { toast.success("Resumed."); detail.reload(); }, (e: unknown) => toast.error(messageOf(e)))}
          >
            <Play /> Resume
          </Button>
        )}
        {isLive(d.status) && (
          <Button
            variant="secondary"
            onClick={() =>
              void (async () => {
                if (!(await confirmAction({ title: "Cancel this run?", description: "Steps that already finished stay finished.", confirmLabel: "Cancel run", danger: true }))) return;
                try { await cancelRun(base, d.run_id); toast.success("Cancelled."); detail.reload(); } catch (e) { toast.error(messageOf(e)); }
              })()
            }
          >
            <Ban /> Cancel run
          </Button>
        )}
      </div>
      <div className="grid gap-4 lg:grid-cols-[minmax(0,1fr)_20rem]">
        <WorkflowGraph steps={definition.steps} agents={names} selected={chosen} onSelect={setSelected} marks={marks} />
        <aside className="space-y-3 rounded-lg border border-border bg-card p-4">
          {chosen ? (
            <>
              <p className="text-sm font-semibold">{chosen}</p>
              <p className="text-xs text-muted">{marks[chosen] ? { succeeded: "Succeeded", failed: "Failed", rejected: "Rejected", skipped: "Skipped: a step before it did not go the way it needed.", waiting: d.pending.some((p) => p.step === chosen) ? "Waiting for an approval." : "Waiting for the time to pass.", running: "Running now." }[marks[chosen]!] : "Not reached yet."}</p>
              {outcome?.error && <p className="whitespace-pre-wrap rounded-md bg-danger/10 p-2 text-xs text-danger" role="alert">{outcome.error}</p>}
              {outcome?.result !== undefined && outcome.result !== null && (
                <pre className="max-h-72 overflow-auto rounded-md bg-badge p-2 text-xs">{typeof outcome.result === "string" ? outcome.result : JSON.stringify(outcome.result, null, 2)}</pre>
              )}
              {waiting.map((p) => (
                <div key={p.step} className="space-y-2 border-t border-border pt-3">
                  <div className="flex flex-wrap items-center gap-x-2 gap-y-1 text-xs text-muted">
                    Waiting for {p.approvers.map((a) => <Principal key={a} id={a} />)}
                  </div>
                  <Input placeholder="A note (optional)" value={comment} maxLength={500} onChange={(e) => setComment(e.target.value)} />
                  <div className="flex gap-2">
                    <Button variant="secondary" onClick={() => void answer(p.step, false)}><X /> Reject</Button>
                    <Button variant="primary" onClick={() => void answer(p.step, true)}><Check /> Approve</Button>
                  </div>
                </div>
              ))}
            </>
          ) : (
            <p className="text-sm text-muted">Select a step to see what it did.</p>
          )}
        </aside>
      </div>
    </div>
  );
}

/** What each card shows: the step's outcome; an open approval is `waiting`; a step whose predecessors are all done and that has no outcome yet is `running`. */
function marksOf(d: RunDetail, steps: { id: string; kind: string; needs: string[] }[]): Record<string, Mark | undefined> {
  const out: Record<string, Mark | undefined> = {};
  const asked = new Set(d.pending.map((p) => p.step));
  for (const s of steps) {
    const done = d.steps[s.id];
    if (done) out[s.id] = done.status;
    else if (asked.has(s.id)) out[s.id] = "waiting";
    else if (isLive(d.status) && s.needs.every((n) => d.steps[n])) out[s.id] = s.kind === "wait" ? "waiting" : "running";
  }
  return out;
}

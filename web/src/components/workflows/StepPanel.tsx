import { Trash2 } from "lucide-react";
import * as api from "@/api";
import { Principal } from "@/components/Principal";
import { PrincipalField } from "@/components/PrincipalField";
import { useLoad } from "@/hooks";
import { useEffect, useState, type ReactNode } from "react";
import { Button, Checkbox, Input, Select, Textarea } from "@/design";
import { say, waitText, wouldLoop } from "@/screens/workflows/model";
import { STEP_KINDS, type Definition, type Expr, type RunIf, type Step } from "@/workflows";
import { kindIcon } from "./WorkflowGraph";

const OPS = [
  { value: "eq", label: "is" },
  { value: "ne", label: "is not" },
  { value: "gt", label: "is more than" },
  { value: "gte", label: "is at least" },
  { value: "lt", label: "is less than" },
  { value: "lte", label: "is at most" },
  { value: "contains", label: "contains" },
  { value: "in", label: "is one of" },
];
const RUN_IF: { value: RunIf; label: string }[] = [
  { value: "all_success", label: "all the steps before it succeeded" },
  { value: "all_done", label: "all the steps before it finished, whatever happened" },
  { value: "any_failed", label: "one of the steps before it failed" },
];
const UNITS = [
  { value: "1", label: "seconds" },
  { value: "60", label: "minutes" },
  { value: "3600", label: "hours" },
  { value: "86400", label: "days" },
];

function Field({ label, hint, children }: { label: string; hint?: string; children: ReactNode }) {
  return (
    <label className="block space-y-1">
      <span className="text-xs font-medium text-foreground/80">{label}</span>
      {children}
      {hint && <span className="block text-2xs text-muted">{hint}</span>}
    </label>
  );
}

/** What a person types for one side of a condition: `params.day`, `steps.check.result.ok`, `true`, `42`, or text. */
export const operandOf = (text: string): Expr => {
  const t = text.trim();
  if (/^(params|steps)\.[A-Za-z0-9_.-]+$/.test(t)) return { ref: t };
  if (t === "true") return true;
  if (t === "false") return false;
  if (t !== "" && Number.isFinite(Number(t))) return Number(t);
  return text;
};
export const textOf = (e: Expr | undefined): string => (e === undefined || e === null ? "" : typeof e === "object" ? ("ref" in e ? e.ref : say(e)) : String(e));

function OperandField({ label, value, onChange, hint }: { label: string; value: Expr | undefined; onChange: (e: Expr) => void; hint?: string }) {
  const [text, setText] = useState(textOf(value));
  useEffect(() => setText(textOf(value)), [value]);
  return (
    <Field label={label} hint={hint ?? "A value, or a path: params.name, steps.<step>.result.<field>"}>
      <Input value={text} onChange={(e) => setText(e.target.value)} onBlur={() => onChange(operandOf(text))} />
    </Field>
  );
}

/** A condition the builder can draw (`left is right`); anything else (and, or, not) is shown as text and edited as JSON. */
function Condition({ value, onChange }: { value: Expr | undefined; onChange: (e: Expr) => void }) {
  const simple = typeof value === "object" && value !== null && "op" in value && value.args.length === 2 && OPS.some((o) => o.value === value.op);
  const [json, setJson] = useState(JSON.stringify(value ?? null, null, 2));
  const [bad, setBad] = useState("");
  useEffect(() => setJson(JSON.stringify(value ?? null, null, 2)), [value]);
  if (simple && typeof value === "object" && value !== null && "op" in value) {
    const [a, b] = value.args as [Expr, Expr];
    return (
      <div className="space-y-2">
        <OperandField label="If" value={a} onChange={(x) => onChange({ op: value.op, args: [x, b] })} />
        <Field label="Compare">
          <Select value={value.op} onValueChange={(op) => onChange({ op, args: [a, b] })} options={OPS} />
        </Field>
        <OperandField label="the value" value={b} onChange={(x) => onChange({ op: value.op, args: [a, x] })} hint="true, false, a number, text, or a path" />
      </div>
    );
  }
  return (
    <div className="space-y-1">
      <p className="text-xs text-muted">{say(value) || "No condition yet."}</p>
      <Field label="Condition as JSON" hint='{"op": "and", "args": [ … ]} — ops: eq ne gt gte lt lte in contains and or not exists'>
        <Textarea
          value={json}
          rows={6}
          className="font-mono text-xs"
          onChange={(e) => {
            setJson(e.target.value);
            try {
              onChange(JSON.parse(e.target.value) as Expr);
              setBad("");
            } catch {
              setBad("Not valid JSON yet.");
            }
          }}
        />
      </Field>
      {bad && <p className="text-2xs text-danger">{bad}</p>}
    </div>
  );
}

function Pick({ title, hint, options, chosen, onChange }: { title: string; hint?: string; options: string[]; chosen: string[]; onChange: (ids: string[]) => void }) {
  return (
    <fieldset className="space-y-1.5">
      <legend className="text-xs font-medium text-foreground/80">{title}</legend>
      {options.length === 0 ? (
        <p className="text-xs text-muted">{hint ?? "No other steps."}</p>
      ) : (
        options.map((id) => (
          <Checkbox key={id} label={id} checked={chosen.includes(id)} onChange={(e) => onChange(e.target.checked ? [...chosen, id] : chosen.filter((c) => c !== id))} />
        ))
      )}
    </fieldset>
  );
}

/** Which pipeline, and what it is run with: the pipeline's own parameters, each a value or a reference to the workflow's. */
function PipelineFields({ ws, step, set }: { ws: string; step: Step; set: (patch: Partial<Step>) => void }) {
  const list = useLoad(() => api.listPipelines(ws), ws);
  const chosen = useLoad(() => (step.pipeline ? api.getPipelineDetail(ws, step.pipeline) : Promise.resolve(null)), `${ws}:${step.pipeline ?? ""}`);
  const params = chosen.data?.definition.params ?? [];
  return (
    <>
      <Field label="Pipeline" hint={list.data && !list.data.length ? "There is no pipeline you can see: make one under Pipelines." : "It runs as you through Loamz Agents, so both of you need the right: a workspace admin adds sp:loamz-agents to the workspace and lets it run the pipeline. A trigger's service principal needs the same right."}>
        <Select value={step.pipeline ?? ""} onValueChange={(pipeline) => set({ pipeline, params: {} })} options={(list.data ?? []).map((p) => ({ value: p.id, label: p.path }))} placeholder={list.loading ? "Loading…" : "Choose a pipeline"} />
      </Field>
      {params.map((p) => (
        <Field key={p.name} label={p.name} hint={p.default !== undefined ? `Left empty: ${String(p.default)}` : "Required. A value, or {{params.name}}."}>
          <Input
            value={String(step.params?.[p.name] ?? "")}
            onChange={(e) => {
              const next = { ...step.params };
              if (e.target.value) next[p.name] = e.target.value;
              else delete next[p.name];
              set({ params: next });
            }}
          />
        </Field>
      ))}
    </>
  );
}

/** The workspace's people and groups to tick, and anyone else added by id. Only the ones chosen see the request. */
function Approvers({ ws, chosen, onChange }: { ws: string; chosen: string[]; onChange: (approvers: string[]) => void }) {
  const members = useLoad(() => api.members(ws).catch(() => [] as api.Member[]), ws);
  const [other, setOther] = useState("");
  const choices = [...new Set([...(members.data ?? []).map((m) => m.principal).filter((p) => !p.startsWith("sp:")), ...chosen])];
  const toggle = (p: string, on: boolean) => onChange(on ? [...chosen, p] : chosen.filter((c) => c !== p));
  return (
    <fieldset className="space-y-1.5">
      <legend className="text-xs font-medium text-foreground/80">Who may approve</legend>
      {members.loading && !members.data ? <p className="text-xs text-muted">Loading people…</p> : null}
      {choices.map((p) => (
        <Checkbox key={p} label={<Principal id={p} />} checked={chosen.includes(p)} onChange={(e) => toggle(p, e.target.checked)} />
      ))}
      <PrincipalField key={chosen.length} size="sm" onChange={setOther} />
      <Button variant="secondary" size="sm" disabled={!other || chosen.includes(other)} onClick={() => { toggle(other, true); setOther(""); }}>
        Add
      </Button>
    </fieldset>
  );
}

/** The form of the selected step, at the right of the graph. Every change goes straight into the draft; nothing is saved until Save. */
export function StepPanel({
  ws,
  definition,
  step,
  agents,
  onChange,
  onRename,
  onRemove,
}: {
  ws: string;
  definition: Definition;
  step: Step;
  agents: { id: string; name: string }[];
  onChange: (s: Step) => void;
  onRename: (to: string) => void;
  onRemove: () => void;
}) {
  const [id, setId] = useState(step.id);
  useEffect(() => setId(step.id), [step.id]);
  const Icon = kindIcon[step.kind];
  const others = definition.steps.filter((s) => s.id !== step.id);
  const followers = others.filter((s) => s.needs.includes(step.id));
  const set = (patch: Partial<Step>) => onChange({ ...step, ...patch });
  const idTaken = id !== step.id && definition.steps.some((s) => s.id === id);
  const unit = step.seconds && step.seconds % 86400 === 0 ? "86400" : step.seconds && step.seconds % 3600 === 0 ? "3600" : step.seconds && step.seconds % 60 === 0 ? "60" : "1";

  return (
    <div className="space-y-4">
      <div className="flex items-center gap-2">
        <span className="flex size-8 items-center justify-center rounded-md bg-badge">
          <Icon className="size-4" />
        </span>
        <div className="min-w-0 flex-1">
          <p className="text-sm font-semibold">{STEP_KINDS.find((k) => k.kind === step.kind)?.label} step</p>
          <p className="text-xs text-muted">{STEP_KINDS.find((k) => k.kind === step.kind)?.blurb}</p>
        </div>
        <Button variant="danger" size="icon-sm" aria-label={`Remove ${step.id}`} title="Remove this step" onClick={onRemove}>
          <Trash2 />
        </Button>
      </div>

      <Field label="Name" hint={idTaken ? "Another step has this name." : "Lowercase letters, digits, - and _. Later steps refer to its result by it."}>
        <Input value={id} aria-invalid={idTaken} onChange={(e) => setId(e.target.value)} onBlur={() => (id && !idTaken && id !== step.id ? onRename(id) : setId(step.id))} />
      </Field>

      {step.kind === "agent" && (
        <>
          <Field label="Agent" hint={agents.length ? undefined : "You have no agent in this workspace yet: make one under Agents."}>
            <Select value={step.agent ?? ""} onValueChange={(agent) => set({ agent })} options={agents.map((a) => ({ value: a.id, label: a.name }))} placeholder="Choose an agent" />
          </Field>
          <Field label="What to ask it" hint="Use {{params.name}} or {{steps.<step>.result.text}} to bring in a value.">
            <Textarea value={step.prompt ?? ""} rows={5} onChange={(e) => set({ prompt: e.target.value })} />
          </Field>
        </>
      )}
      {step.kind === "pipeline" && <PipelineFields ws={ws} step={step} set={set} />}
      {step.kind === "approval" && (
        <Approvers ws={ws} chosen={step.approvers ?? []} onChange={(approvers) => set({ approvers })} />
      )}
      {step.kind === "wait" && (
        <div className="flex gap-2">
          <Field label="Wait for">
            <Input type="number" min={0} value={(step.seconds ?? 0) / Number(unit)} onChange={(e) => set({ seconds: Math.max(0, Number(e.target.value) || 0) * Number(unit) })} />
          </Field>
          <Field label="Unit">
            <Select value={unit} onValueChange={(u) => set({ seconds: ((step.seconds ?? 0) / Number(unit)) * Number(u) })} options={UNITS} />
          </Field>
        </div>
      )}
      {step.kind === "set" && <OperandField label="Value" value={step.value} onChange={(value) => set({ value })} hint="Later steps read it as steps.<name>.result" />}
      {step.kind === "branch" && (
        <>
          <Condition value={step.when} onChange={(when) => set({ when })} />
          <Pick title="If true, go on with" hint="Add the steps that come after this one first (the + on its card), then choose here." options={followers.map((s) => s.id)} chosen={step.then ?? []} onChange={(then) => set({ then, otherwise: (step.otherwise ?? []).filter((o) => !then.includes(o)) })} />
          <Pick title="Otherwise go on with" options={followers.map((s) => s.id)} chosen={step.otherwise ?? []} onChange={(otherwise) => set({ otherwise, then: (step.then ?? []).filter((t) => !otherwise.includes(t)) })} />
        </>
      )}

      <Pick
        title="Runs after"
        hint="Nothing: it starts at once."
        options={others.filter((o) => !wouldLoop(definition.steps, o.id, step.id) || step.needs.includes(o.id)).map((o) => o.id)}
        chosen={step.needs}
        onChange={(needs) => set({ needs })}
      />
      {step.needs.length > 1 || step.run_if === "all_done" || step.run_if === "any_failed" ? (
        <Field label="Runs when">
          <Select value={step.run_if ?? "all_success"} onValueChange={(v) => set({ run_if: v as RunIf })} options={RUN_IF} />
        </Field>
      ) : null}

      <details className="text-sm">
        <summary className="cursor-pointer text-xs font-medium text-muted hover:text-foreground">Retries and time limit</summary>
        <div className="mt-2 flex gap-2">
          <Field label="Retries (0–5)">
            <Input type="number" min={0} max={5} value={step.retry?.max ?? 0} onChange={(e) => set({ retry: { max: Math.min(5, Math.max(0, Number(e.target.value) || 0)), backoff_s: step.retry?.backoff_s ?? 1 } })} />
          </Field>
          <Field label="Stops after" hint={waitText(step.timeout_s ?? 300)}>
            <Input type="number" min={1} value={step.timeout_s ?? 300} onChange={(e) => set({ timeout_s: Math.max(1, Number(e.target.value) || 300) })} />
          </Field>
        </div>
      </details>
    </div>
  );
}

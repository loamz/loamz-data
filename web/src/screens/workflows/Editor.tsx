import { Code2, Plus, Save, UploadCloud } from "lucide-react";
import { useMemo, useState } from "react";
import { Button, Input, Menu, MenuContent, MenuItem, MenuTrigger, Segmented, Textarea, toast } from "@/design";
import { StepPanel } from "@/components/workflows/StepPanel";
import { WorkflowGraph, kindIcon } from "@/components/workflows/WorkflowGraph";
import { STEP_KINDS, type Definition, type StepKind, type Workflow } from "@/workflows";
import { newStep, removeStep, renameStep, problems } from "./model";
import { messageOf } from "./use";

const same = (a: unknown, b: unknown) => JSON.stringify(a) === JSON.stringify(b);

/** The Steps tab: the draft as a graph, the selected step's form beside it, the workflow's parameters when no step is chosen, and the draft as code. */
export function Editor({
  ws,
  workflow,
  agents,
  names,
  onSave,
  onPublish,
}: {
  ws: string;
  workflow: Workflow;
  agents: { id: string; name: string }[];
  names: Record<string, string>;
  onSave: (d: Definition) => Promise<{ errors: string[] }>;
  onPublish: () => Promise<void>;
}) {
  const [draft, setDraft] = useState<Definition>(workflow.draft);
  const [selected, setSelected] = useState<string | null>(workflow.draft.steps[0]?.id ?? null);
  const [view, setView] = useState<"graph" | "code">("graph");
  const [code, setCode] = useState("");
  const [codeError, setCodeError] = useState("");
  const [saving, setSaving] = useState(false);
  const [errors, setErrors] = useState<string[]>([]);
  const dirty = !same(draft, workflow.draft);
  const step = draft.steps.find((s) => s.id === selected) ?? null;
  const mine = useMemo(() => problems(draft), [draft]);

  const add = (kind: StepKind, after: string | null) => {
    const made = newStep(draft.steps, kind, after, agents[0]?.id ?? "");
    setDraft({ ...draft, steps: [...draft.steps, made] });
    setSelected(made.id);
    setView("graph");
  };
  const save = async (): Promise<boolean> => {
    setSaving(true);
    try {
      const out = await onSave(draft);
      setErrors(out.errors);
      if (out.errors.length) toast.error("Saved, but the server found a problem.");
      else toast.success("Draft saved.");
      return !out.errors.length;
    } catch (e) {
      setErrors([messageOf(e)]);
      return false;
    } finally {
      setSaving(false);
    }
  };
  const openCode = () => {
    setCode(JSON.stringify(draft, null, 2));
    setCodeError("");
    setView("code");
  };
  const fromCode = (text: string) => {
    setCode(text);
    try {
      const parsed = JSON.parse(text) as Definition;
      if (!Array.isArray(parsed.steps)) throw new Error("It needs a list of steps.");
      setDraft({ name: parsed.name ?? draft.name, params: parsed.params ?? {}, steps: parsed.steps.map((s) => ({ ...s, needs: s.needs ?? [] })) });
      setCodeError("");
    } catch (e) {
      setCodeError(e instanceof Error ? e.message : "Not valid JSON.");
    }
  };

  return (
    <div className="space-y-3">
      <div className="flex flex-wrap items-center gap-2">
        <Menu>
          <MenuTrigger asChild><Button variant="secondary"><Plus /> Add step</Button></MenuTrigger>
          <MenuContent align="start">
            {STEP_KINDS.map((k) => {
              const Icon = kindIcon[k.kind];
              return (
                <MenuItem key={k.kind} onSelect={() => add(k.kind, selected ?? draft.steps[draft.steps.length - 1]?.id ?? null)}>
                  <Icon className="mr-2 size-4" /> {k.label}
                  <span className="ml-3 text-xs text-muted">{k.blurb}</span>
                </MenuItem>
              );
            })}
          </MenuContent>
        </Menu>
        <Segmented label="View" value={view} onChange={(v) => (v === "code" ? openCode() : setView("graph"))} options={[{ value: "graph", label: "Graph" }, { value: "code", label: "Code" }]} />
        <span className="flex-1" />
        {dirty && <span className="text-xs text-muted">Unsaved changes</span>}
        <Button variant="secondary" disabled={!dirty || saving || !!codeError} onClick={() => void save()}><Save /> Save draft</Button>
        <Button
          variant="primary"
          disabled={saving || mine.length > 0 || !!codeError}
          title={mine[0] ?? "Saves the draft, checks it, and makes it the version people run"}
          onClick={() =>
            void (async () => {
              if (dirty && !(await save())) return;
              await onPublish().catch((e: unknown) => setErrors([messageOf(e)]));
            })()
          }
        >
          <UploadCloud /> Publish
        </Button>
      </div>

      {(errors.length > 0 || (dirty && mine.length > 0)) && (
        <ul className="space-y-0.5 rounded-md border border-danger/40 bg-danger/5 px-3 py-2 text-xs text-danger" role="alert">
          {(errors.length ? errors : mine).map((e) => <li key={e}>{e}</li>)}
        </ul>
      )}

      {view === "code" ? (
        <div className="space-y-1">
          <Textarea value={code} rows={24} spellCheck={false} className="font-mono text-xs" onChange={(e) => fromCode(e.target.value)} />
          {codeError ? <p className="text-xs text-danger"><Code2 className="mr-1 inline size-3" />{codeError}</p> : <p className="text-2xs text-muted">The same definition as the graph. It saves the same way.</p>}
        </div>
      ) : (
        <div className="grid gap-4 lg:grid-cols-[minmax(0,1fr)_20rem]">
          <WorkflowGraph steps={draft.steps} agents={names} selected={selected} onSelect={setSelected} onAddAfter={(id) => add("agent", id)} />
          <aside className="rounded-lg border border-border bg-card p-4">
            {step ? (
              <StepPanel
                ws={ws}
                definition={draft}
                step={step}
                agents={agents}
                onChange={(s) => setDraft({ ...draft, steps: draft.steps.map((x) => (x.id === s.id ? s : x)) })}
                onRename={(to) => {
                  setDraft(renameStep(draft, step.id, to));
                  setSelected(to);
                }}
                onRemove={() => {
                  setDraft(removeStep(draft, step.id));
                  setSelected(null);
                }}
              />
            ) : (
              <Params draft={draft} onChange={setDraft} />
            )}
          </aside>
        </div>
      )}
    </div>
  );
}

const asValue = (text: string, was: string | number | boolean | null | undefined) => (typeof was === "number" && text !== "" && Number.isFinite(Number(text)) ? Number(text) : typeof was === "boolean" ? text === "true" : text);

function Params({ draft, onChange }: { draft: Definition; onChange: (d: Definition) => void }) {
  const entries = Object.entries(draft.params ?? {});
  const [name, setName] = useState("");
  return (
    <div className="space-y-3">
      <div>
        <p className="text-sm font-semibold">Parameters</p>
        <p className="text-xs text-muted">Values a run can be given. Steps read them as <code>params.name</code>. Select a step to edit it.</p>
      </div>
      {entries.map(([k, v]) => (
        <label key={k} className="block space-y-1">
          <span className="flex items-center justify-between text-xs font-medium"><span>{k}</span>
            <button type="button" className="cursor-pointer text-muted hover:text-danger" onClick={() => onChange({ ...draft, params: Object.fromEntries(entries.filter(([n]) => n !== k)) })}>Remove</button>
          </span>
          <Input value={String(v ?? "")} onChange={(e) => onChange({ ...draft, params: { ...draft.params, [k]: asValue(e.target.value, v) } })} />
        </label>
      ))}
      <div className="flex gap-2">
        <Input placeholder="New parameter" value={name} maxLength={40} onChange={(e) => setName(e.target.value)} />
        <Button variant="secondary" disabled={!/^[A-Za-z_][A-Za-z0-9_-]*$/.test(name) || name in (draft.params ?? {})} onClick={() => { onChange({ ...draft, params: { ...draft.params, [name]: "" } }); setName(""); }}>Add</Button>
      </div>
    </div>
  );
}

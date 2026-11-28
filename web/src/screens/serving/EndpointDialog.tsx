import { Plus, X } from "lucide-react";
import { useEffect, useState, type ReactNode } from "react";
import * as api from "@/api";
import { Button, Dialog, DialogContent, DialogFooter, Input, Segmented, Select, toast } from "@/design";
import { MAX_ENV, buildDefinition, emptyDraft, envName, toDraft, type Draft } from "./definition";

const ANY = "any";

interface Choices {
  schemas: { value: string; label: string }[];
  models: { value: string; label: string }[];
  computes: { value: string; label: string }[];
  secrets: string[];
}

function Field({ label, hint, children }: { label: string; hint?: string; children: ReactNode }) {
  return (
    <div className="flex flex-col gap-1">
      <span className="text-xs font-medium">{label}</span>
      {children}
      {hint && <span className="text-xs text-muted">{hint}</span>}
    </div>
  );
}

/**
 * Create an endpoint (`edit` absent) or change a stopped one. The definition is the one the server saves: the model, one version or one alias,
 * the compute, the limits, and workspace secrets by name. A refusal from the server is shown as it came.
 */
export function EndpointDialog({ ws, open, onOpenChange, onDone, edit }: { ws: string; open: boolean; onOpenChange: (open: boolean) => void; onDone: (created?: string) => void; edit?: { id: string; definition: api.ServingDefinition; owner: boolean } }) {
  const [draft, setDraft] = useState<Draft>(emptyDraft);
  const [schema, setSchema] = useState("");
  const [name, setName] = useState("");
  const [choices, setChoices] = useState<Choices>({ schemas: [], models: [], computes: [], secrets: [] });
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  const set = (patch: Partial<Draft>) => setDraft((d) => ({ ...d, ...patch }));

  useEffect(() => {
    if (!open) return;
    setDraft(edit ? toDraft(edit.definition) : emptyDraft);
    setSchema("");
    setName("");
    setError("");
    let live = true;
    setLoading(true);
    Promise.all([
      edit ? Promise.resolve([]) : api.search(ws, { kind: "schema" }),
      api.search(ws, { kind: "model" }),
      api.computeTargets(ws),
      api.runSecrets(ws).catch(() => [] as api.RunSecret[]),
    ]).then(
      ([schemas, models, computes, secrets]) => {
        if (!live) return;
        setChoices({
          schemas: schemas.map((s) => ({ value: s.id, label: s.path || s.name })),
          models: models.map((m) => ({ value: m.path || m.name, label: m.path || m.name })),
          // A serverless warehouse runs SQL only; an endpoint needs a machine of the workspace.
          computes: computes.filter((c) => c.kind === "agent").map((c) => ({ value: c.name, label: c.name })),
          secrets: secrets.map((s) => s.name),
        });
      },
      (e: Error) => live && setError(e.message),
    ).finally(() => live && setLoading(false));
    return () => {
      live = false;
    };
    // `edit` is read when the dialog opens; a new object each render must not reset what is being typed.
  }, [open, ws, edit?.id]); // eslint-disable-line react-hooks/exhaustive-deps

  const locked = edit !== undefined && !edit.owner;
  async function save() {
    const built = buildDefinition(draft);
    if (!built.ok) return setError(built.error);
    if (!edit && (!schema || !name.trim())) return setError("Choose the schema and give the endpoint a name.");
    setBusy(true);
    setError("");
    try {
      if (edit) {
        await api.updateServing(ws, edit.id, built.definition);
        toast.success("Endpoint changed");
        onOpenChange(false);
        onDone();
      } else {
        const created = await api.createServing(ws, schema, name.trim(), built.definition);
        toast.success(`Created ${name.trim()}`, "It is stopped. Start it when you are ready.");
        onOpenChange(false);
        onDone(created.id);
      }
    } catch (e) {
      setError((e as Error).message);
    } finally {
      setBusy(false);
    }
  }
  const unused = choices.secrets.filter((s) => !draft.secrets.includes(s));
  const computeOptions = [{ value: ANY, label: "Any compute" }, ...choices.computes, ...(draft.compute && !choices.computes.some((c) => c.value === draft.compute) ? [{ value: draft.compute, label: draft.compute }] : [])];
  const modelOptions = draft.model && !choices.models.some((m) => m.value === draft.model) ? [{ value: draft.model, label: draft.model }, ...choices.models] : choices.models;

  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogContent title={edit ? "Edit endpoint" : "Create serving endpoint"} description={edit ? "Changes apply the next time it starts." : "Serve one version of a registered model."} className="max-w-xl">
        <form
          noValidate
          className="flex flex-col gap-3 px-0.5 pb-0.5"
          onSubmit={(e) => {
            e.preventDefault();
            void save();
          }}
        >
          {error && <p role="alert" className="text-sm text-danger">{error}</p>}
          {!edit && (
            <div className="grid gap-3 sm:grid-cols-2">
              <Field label="Schema">
                <Select aria-label="Schema" value={schema} onValueChange={setSchema} options={choices.schemas} placeholder={loading ? "Loading…" : "Choose a schema"} />
              </Field>
              <Field label="Name">
                <Input aria-label="Name" value={name} onChange={(e) => setName(e.target.value)} placeholder="fare_model" autoComplete="off" />
              </Field>
            </div>
          )}
          <Field label="Registered model" hint={!loading && modelOptions.length === 0 ? "No registered model is visible to you in this workspace yet." : locked ? "Only the owner can change the model or its secrets." : undefined}>
            <Select aria-label="Registered model" value={draft.model} onValueChange={(model) => set({ model })} options={modelOptions} placeholder={loading ? "Loading…" : "Choose a model"} disabled={locked} />
          </Field>
          <div className="grid gap-3 sm:grid-cols-2">
            <Field label="Serve">
              <div>
                <Segmented label="Serve" value={draft.pin} onChange={(pin) => set({ pin })} options={[{ value: "version", label: "A version" }, { value: "alias", label: "An alias" }]} className={locked ? "pointer-events-none opacity-50" : undefined} />
              </div>
            </Field>
            {draft.pin === "version" ? (
              <Field label="Version">
                <Input aria-label="Version" inputMode="numeric" value={draft.version} onChange={(e) => set({ version: e.target.value })} placeholder="3" disabled={locked} />
              </Field>
            ) : (
              <Field label="Alias" hint="Followed each time the endpoint starts.">
                <Input aria-label="Alias" value={draft.alias} onChange={(e) => set({ alias: e.target.value })} placeholder="champion" disabled={locked} />
              </Field>
            )}
          </div>
          <Field label="Compute" hint="A machine of this workspace. Serverless SQL warehouses cannot serve a model.">
            <Select aria-label="Compute" value={draft.compute || ANY} onValueChange={(v) => set({ compute: v === ANY ? "" : v })} options={computeOptions} />
          </Field>
          <div className="grid gap-3 sm:grid-cols-3">
            <Field label="Memory (GB)">
              <Input aria-label="Memory in GB" type="number" min="0.125" step="any" value={draft.memoryGb} onChange={(e) => set({ memoryGb: e.target.value })} />
            </Field>
            <Field label="CPUs">
              <Input aria-label="CPUs" type="number" min="0.1" step="any" value={draft.cpus} onChange={(e) => set({ cpus: e.target.value })} />
            </Field>
            <Field label="Stop when idle (min)">
              <Input aria-label="Idle minutes" type="number" min="1" step="1" value={draft.idleMinutes} onChange={(e) => set({ idleMinutes: e.target.value })} />
            </Field>
          </div>
          <Field label="Minimum instances" hint={draft.minInstances === "0" ? "Stops itself after the idle time and wakes on the next request." : "Stays running once started, even when idle."}>
            <div>
              <Segmented label="Minimum instances" value={draft.minInstances} onChange={(minInstances) => set({ minInstances })} options={[{ value: "0", label: "0" }, { value: "1", label: "1" }]} />
            </div>
          </Field>
          <Field label="Environment" hint={`Each entry gives the model one workspace secret as LOAMZ_SECRET_<NAME>; its value is never shown here. Up to ${MAX_ENV}.`}>
            <div className="flex flex-col gap-2">
              {draft.secrets.map((secret, i) => (
                <div key={i} className="flex items-center gap-2">
                  <Select
                    aria-label={`Secret ${i + 1}`}
                    className="flex-1"
                    value={secret}
                    onValueChange={(v) => set({ secrets: draft.secrets.map((s, n) => (n === i ? v : s)) })}
                    options={[...new Set([secret, ...unused].filter(Boolean))].map((s) => ({ value: s, label: `${envName(s)}` }))}
                    placeholder="Choose a secret"
                    disabled={locked}
                  />
                  <Button type="button" variant="ghost" size="icon-sm" aria-label={`Remove secret ${i + 1}`} disabled={locked} onClick={() => set({ secrets: draft.secrets.filter((_, n) => n !== i) })}>
                    <X />
                  </Button>
                </div>
              ))}
              {draft.secrets.length < MAX_ENV && !locked && (
                <div>
                  <Button type="button" variant="secondary" size="sm" disabled={unused.length === 0} onClick={() => set({ secrets: [...draft.secrets, ""] })}>
                    <Plus /> Add a secret
                  </Button>
                  {!loading && choices.secrets.length === 0 && <span className="ml-2 text-xs text-muted">This workspace has no secrets yet.</span>}
                </div>
              )}
            </div>
          </Field>
          <DialogFooter className="mt-1">
            <Button type="button" variant="secondary" onClick={() => onOpenChange(false)}>
              Cancel
            </Button>
            <Button type="submit" variant="primary" disabled={busy || loading}>
              {busy ? "Saving…" : edit ? "Save" : "Create"}
            </Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  );
}

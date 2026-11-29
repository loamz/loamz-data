import { Activity, KeyRound, Network, Plus, ReceiptText, Trash2, Wallet } from "lucide-react";
import { useEffect, useState, type ReactNode } from "react";
import { ApiError } from "@/api";
import { Principal } from "@/components/Principal";
import { PrincipalField } from "@/components/PrincipalField";
import { Badge, Button, DataTable, Dialog, DialogContent, DialogFooter, Input, Page, PageEmpty, Select, Tabs, TabsContent, TabsList, TabsTrigger, confirmAction, toast, type Column } from "@/design";
import { when } from "@/format";
import { useLoad } from "@/hooks";
import { request, type Budget, type Endpoint, type Secret, type Trace, type UsageRow } from "./client";

const enc = encodeURIComponent;
const opts = (a: string[]) => a.map((value) => ({ value, label: value }));
const PROVIDERS = ["openai", "anthropic", "openai-compatible"];
/** An address for a provider must be https (MLflow refuses anything else); blank means the provider's own. */
const httpsOrBlank = (v: string) => v === "" || /^https:\/\/[^\s]+$/i.test(v);
const money = (n: number) => `$${n.toFixed(n !== 0 && Math.abs(n) < 1 ? 4 : 2)}`;
const count = (n: number) => n.toLocaleString();

function errorMessage(e: unknown) {
  if (e instanceof ApiError && (e.status === 404 || e.status === 403)) return "You cannot see this data. Ask a workspace admin for access.";
  if (e instanceof ApiError && e.status === 503) return "The gateway key is not configured on this host yet. Ask an administrator to set it before adding provider keys.";
  return e instanceof Error ? e.message : "Something went wrong.";
}

/** One change to the gateway: says how it went, and answers whether it did. */
async function change(ws: string, path: string, method: string, done: string, body?: object): Promise<boolean> {
  try {
    await request(ws, path, method, body);
    toast.success(done);
    return true;
  } catch (e) {
    toast.error(errorMessage(e));
    return false;
  }
}

async function remove(ws: string, path: string, what: string): Promise<boolean> {
  if (!(await confirmAction({ title: `Delete ${what}?`, description: "This cannot be undone.", confirmLabel: "Delete", danger: true }))) return false;
  return change(ws, path, "DELETE", "Deleted.");
}

function Field({ label, hint, children }: { label: string; hint?: string; children: ReactNode }) {
  return (
    <label className="block space-y-1">
      <span className="text-xs font-medium">{label}</span>
      {children}
      {hint && <span className="block text-2xs text-muted">{hint}</span>}
    </label>
  );
}

/** A tab's frame: what it is, its one action, and the list. */
function Panel({ about, action, loading, error, children }: { about: string; action?: ReactNode; loading: boolean; error?: ApiError; children: ReactNode }) {
  return (
    <section className="flex flex-col gap-3 pt-3">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <p className="text-sm text-muted">{about}</p>
        {action}
      </div>
      {loading ? <p className="text-sm text-muted">Loading…</p> : error ? <p role="alert" className="text-sm text-danger">{errorMessage(error)}</p> : children}
    </section>
  );
}

const Delete = ({ label, onClick }: { label: string; onClick: () => void }) => (
  <Button variant="danger" size="icon-sm" aria-label={`Delete ${label}`} onClick={onClick}>
    <Trash2 />
  </Button>
);

export function Gateway({ ws, admin }: { ws: string; admin: boolean }) {
  const [tab, setTab] = useState(admin ? "endpoints" : "usage");
  const tabs = admin ? ["endpoints", "keys", "access", "usage", "budgets", "traces"] : ["usage"];
  return (
    <Page title={admin ? "AI Gateway" : "Usage"} subtitle={admin ? "One door to model providers: their keys stay here, and every call is counted, traced and held to a budget." : "What your model calls used."}>
      <Tabs value={tab} onValueChange={setTab}>
        <TabsList variant="line" className="max-w-full overflow-x-auto">
          {tabs.map((t) => (
            <TabsTrigger key={t} value={t}>
              {t[0]!.toUpperCase() + t.slice(1)}
            </TabsTrigger>
          ))}
        </TabsList>
        {admin && <TabsContent value="endpoints"><Endpoints ws={ws} onNeedKey={() => setTab("keys")} /></TabsContent>}
        {admin && <TabsContent value="keys"><Keys ws={ws} /></TabsContent>}
        {admin && <TabsContent value="access"><Access ws={ws} /></TabsContent>}
        <TabsContent value="usage"><Usage ws={ws} /></TabsContent>
        {admin && <TabsContent value="budgets"><Budgets ws={ws} /></TabsContent>}
        {admin && <TabsContent value="traces"><Traces ws={ws} /></TabsContent>}
      </Tabs>
    </Page>
  );
}

const useItems = <T,>(ws: string, path: string) => useLoad(async () => (await request<{ items: T[] }>(ws, path)).items, `${ws}:${path}`);

function Endpoints({ ws, onNeedKey }: { ws: string; onNeedKey: () => void }) {
  const list = useItems<Endpoint>(ws, "/gateway/endpoints");
  const [creating, setCreating] = useState(false);
  const rows = list.data ?? [];
  const columns: Column<Endpoint>[] = [
    { key: "name", header: "Name", cell: (e) => <span className="font-medium">{e.name}</span> },
    { key: "kind", header: "Kind", cell: (e) => <Badge>{e.kind}</Badge>, width: "fit" },
    { key: "models", header: "Models", cell: (e) => e.models.map((m) => `${m.provider} / ${m.model}`).join(", "), width: "fill" },
    { key: "made", header: "Made", cell: (e) => <span className="text-muted">{when(e.created_ms)}</span>, width: "fit" },
    { key: "x", header: "", cell: (e) => <Delete label={e.name} onClick={() => void remove(ws, `/gateway/endpoints/${enc(e.id)}`, e.name).then((ok) => ok && list.reload())} />, width: "fit", align: "right" },
  ];
  return (
    <Panel about="An endpoint is a name your code calls; it stands for a provider's model." loading={list.loading && !list.data} error={list.error} action={rows.length > 0 && <Button variant="primary" onClick={() => setCreating(true)}><Plus /> Create endpoint</Button>}>
      {rows.length ? <DataTable columns={columns} rows={rows} rowKey={(e) => e.id} /> : <PageEmpty icon={Network} title="No endpoints yet" action={<Button variant="primary" onClick={() => setCreating(true)}><Plus /> Create endpoint</Button>}>An endpoint needs a provider key first, then a name and a model.</PageEmpty>}
      {creating && <NewEndpoint ws={ws} onNeedKey={onNeedKey} onClose={() => setCreating(false)} onMade={() => { setCreating(false); list.reload(); }} />}
    </Panel>
  );
}

function NewEndpoint({ ws, onClose, onMade, onNeedKey }: { ws: string; onClose: () => void; onMade: () => void; onNeedKey: () => void }) {
  const keys = useItems<Secret>(ws, "/gateway/secrets");
  const [name, setName] = useState("");
  const [kind, setKind] = useState("chat");
  const [provider, setProvider] = useState("openai");
  const [model, setModel] = useState("");
  const [secret, setSecret] = useState("");
  const [weight, setWeight] = useState("1");
  const [fallback, setFallback] = useState({ model: "", provider: "openai", secret: "" });
  const keyOptions = (keys.data ?? []).map((s) => ({ value: s.name, label: `${s.name} (${s.provider})` }));
  const create = async () => {
    const models = [{ provider, model, secret, weight: Number(weight) }, ...(fallback.model ? [{ provider: fallback.provider, model: fallback.model, secret: fallback.secret, weight: 1 }] : [])];
    if (await change(ws, "/gateway/endpoints", "POST", "Endpoint created.", { name, description: "", kind, models })) onMade();
  };
  return (
    <Dialog open onOpenChange={(o) => !o && onClose()}>
      <DialogContent title="Create endpoint">
        <div className="space-y-3">
          {!keys.loading && !keyOptions.length && (
            <p className="text-sm text-muted">
              Add a provider key first. <button type="button" className="cursor-pointer text-accent hover:underline" onClick={() => { onClose(); onNeedKey(); }}>Go to Keys</button>
            </p>
          )}
          <Field label="Name"><Input aria-label="Endpoint name" value={name} autoFocus onChange={(e) => setName(e.target.value)} /></Field>
          <Field label="Kind"><Select aria-label="Kind" value={kind} onValueChange={setKind} options={opts(["chat", "embedding"])} /></Field>
          <Field label="Provider"><Select aria-label="Provider" value={provider} onValueChange={setProvider} options={opts(PROVIDERS)} /></Field>
          <Field label="Model" hint="The provider's own name for it."><Input aria-label="Model" value={model} onChange={(e) => setModel(e.target.value)} /></Field>
          <Field label="Key"><Select aria-label="Key" value={secret} onValueChange={setSecret} options={keyOptions} placeholder="Choose a key" /></Field>
          <details>
            <summary className="cursor-pointer text-xs font-medium text-muted">Traffic and fallback</summary>
            <div className="mt-2 space-y-3">
              <Field label="Weight"><Input aria-label="Weight" type="number" min="1" value={weight} onChange={(e) => setWeight(e.target.value)} /></Field>
              <Field label="Fallback model (optional)" hint="Tried when the first fails."><Input aria-label="Fallback model" value={fallback.model} onChange={(e) => setFallback({ ...fallback, model: e.target.value })} /></Field>
              {fallback.model && (
                <>
                  <Field label="Fallback provider"><Select aria-label="Fallback provider" value={fallback.provider} onValueChange={(v) => setFallback({ ...fallback, provider: v })} options={opts(PROVIDERS)} /></Field>
                  <Field label="Fallback key"><Select aria-label="Fallback key" value={fallback.secret} onValueChange={(v) => setFallback({ ...fallback, secret: v })} options={keyOptions} placeholder="Choose a key" /></Field>
                </>
              )}
            </div>
          </details>
        </div>
        <DialogFooter>
          <Button variant="ghost" onClick={onClose}>Cancel</Button>
          <Button variant="primary" disabled={!name || !model || !secret || (!!fallback.model && !fallback.secret)} onClick={() => void create()}>Create endpoint</Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}

function Keys({ ws }: { ws: string }) {
  const list = useItems<Secret>(ws, "/gateway/secrets");
  // `null`: closed. `""`: a new key. A name: that key is being given a new value.
  const [editing, setEditing] = useState<Secret | "new" | null>(null);
  const rows = list.data ?? [];
  const columns: Column<Secret>[] = [
    { key: "name", header: "Name", cell: (s) => <span className="font-medium">{s.name}</span> },
    { key: "provider", header: "Provider", cell: (s) => s.provider, width: "fit" },
    { key: "base", header: "Address", cell: (s) => <span className="text-muted">{s.api_base ?? "the provider's own"}</span>, width: "fill" },
    { key: "used", header: "Last used", cell: (s) => <span className="text-muted">{s.last_used_ms ? when(s.last_used_ms) : "never"}</span>, width: "fit" },
    {
      key: "x",
      header: "",
      width: "fit",
      align: "right",
      cell: (s) => (
        <span className="inline-flex gap-1">
          <Button variant="ghost" size="sm" onClick={() => setEditing(s)}>Rotate</Button>
          <Delete label={s.name} onClick={() => void remove(ws, `/gateway/secrets/${enc(s.name)}`, s.name).then((ok) => ok && list.reload())} />
        </span>
      ),
    },
  ];
  return (
    <Panel about="Provider keys are kept in the vault. Nobody can read one back." loading={list.loading && !list.data} error={list.error} action={rows.length > 0 && <Button variant="primary" onClick={() => setEditing("new")}><Plus /> Add key</Button>}>
      {rows.length ? <DataTable columns={columns} rows={rows} rowKey={(s) => s.name} /> : <PageEmpty icon={KeyRound} title="No keys yet" action={<Button variant="primary" onClick={() => setEditing("new")}><Plus /> Add key</Button>}>Add the key your model provider gave you.</PageEmpty>}
      {editing && <KeyDialog ws={ws} existing={editing === "new" ? null : editing} onClose={() => setEditing(null)} onDone={() => { setEditing(null); list.reload(); }} />}
    </Panel>
  );
}

function KeyDialog({ ws, existing, onClose, onDone }: { ws: string; existing: Secret | null; onClose: () => void; onDone: () => void }) {
  const [name, setName] = useState(existing?.name ?? "");
  const [provider, setProvider] = useState(existing?.provider ?? "openai");
  const [key, setKey] = useState("");
  const [base, setBase] = useState("");
  const save = async () => {
    const address = base || existing?.api_base || "";
    const body = { name, provider, api_key: key, ...(address ? { api_base: address } : {}) };
    const ok = existing ? await change(ws, `/gateway/secrets/${enc(existing.name)}`, "PUT", "Key replaced.", body) : await change(ws, "/gateway/secrets", "POST", "Key added.", body);
    if (ok) onDone();
  };
  return (
    <Dialog open onOpenChange={(o) => !o && onClose()}>
      <DialogContent title={existing ? `Rotate ${existing.name}` : "Add key"} description={existing ? "Endpoints that use it go on with the new value." : undefined}>
        <div className="space-y-3">
          {!existing && (
            <>
              <Field label="Name"><Input aria-label="Key name" value={name} autoFocus onChange={(e) => setName(e.target.value)} /></Field>
              <Field label="Provider"><Select aria-label="Key provider" value={provider} onValueChange={setProvider} options={opts(PROVIDERS)} /></Field>
            </>
          )}
          <Field label="Key" hint="Written once, never shown again."><Input aria-label="Key value" type="password" autoComplete="off" value={key} onChange={(e) => setKey(e.target.value)} /></Field>
          <Field label="API base URL (optional)" hint="An https address, for a provider of your own."><Input aria-label="API base URL (HTTPS)" type="url" value={base} placeholder={existing?.api_base ?? "https://…"} onChange={(e) => setBase(e.target.value)} /></Field>
        </div>
        <DialogFooter>
          <Button variant="ghost" onClick={onClose}>Cancel</Button>
          <Button variant="primary" disabled={!name || !key || !httpsOrBlank(base)} onClick={() => void save()}>{existing ? "Rotate" : "Add key"}</Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}

function Access({ ws }: { ws: string }) {
  const endpoints = useItems<Endpoint>(ws, "/gateway/endpoints");
  const [endpoint, setEndpoint] = useState("");
  const chosen = endpoint || endpoints.data?.[0]?.id || "";
  const access = useLoad(async () => (chosen ? (await request<{ principals: { principal: string }[] }>(ws, `/gateway/endpoints/${enc(chosen)}/access`)).principals.map((p) => p.principal) : []), `${ws}:${chosen}`);
  const [principal, setPrincipal] = useState("");
  const [added, setAdded] = useState(0);
  const set = async (next: string[], done: string) => {
    if (await change(ws, `/gateway/endpoints/${enc(chosen)}/access`, "PUT", done, { principals: next.map((x) => ({ principal: x, can: "use" })) })) {
      access.reload();
      setPrincipal("");
      setAdded((n) => n + 1);
    }
  };
  const people = access.data ?? [];
  return (
    <Panel about="Who may call an endpoint. Workspace admins always may." loading={endpoints.loading && !endpoints.data} error={endpoints.error ?? access.error}>
      {!endpoints.data?.length ? (
        <PageEmpty icon={Network} title="No endpoints yet">Create an endpoint, then say who may use it.</PageEmpty>
      ) : (
        <div className="max-w-2xl space-y-3">
          <Field label="Endpoint"><Select aria-label="Endpoint" value={chosen} onValueChange={setEndpoint} options={endpoints.data.map((e) => ({ value: e.id, label: e.name }))} /></Field>
          <ul className="divide-y divide-border rounded-lg border border-border">
            {people.length === 0 && <li className="px-4 py-3 text-sm text-muted">Nobody besides admins.</li>}
            {people.map((p) => (
              <li key={p} className="flex items-center justify-between gap-2 px-4 py-2">
                <Principal id={p} />
                <Button variant="ghost" size="sm" onClick={() => void set(people.filter((x) => x !== p), "Access removed.")}>Remove</Button>
              </li>
            ))}
          </ul>
          <div className="flex flex-wrap items-center gap-2">
            <PrincipalField key={added} onChange={setPrincipal} />
            <Button variant="primary" disabled={!principal || principal.startsWith("sp:")} onClick={() => void set([...new Set([...people, principal])], "Access given.")}>Give use</Button>
          </div>
          {principal.startsWith("sp:") && <p className="text-xs text-muted">Choose a person or a group: a service principal cannot be given an endpoint.</p>}
        </div>
      )}
    </Panel>
  );
}

function Usage({ ws }: { ws: string }) {
  const [by, setBy] = useState("day");
  const [since, setSince] = useState("");
  const [until, setUntil] = useState("");
  const query = new URLSearchParams({ by });
  if (since) query.set("since_ms", String(new Date(since).getTime()));
  if (until) query.set("until_ms", String(new Date(until).getTime() + 86400000));
  const list = useItems<UsageRow>(ws, `/gateway/usage?${query}`);
  const rows = list.data ?? [];
  const most = Math.max(...rows.map((r) => r.input_tokens + r.output_tokens), 1);
  const total = rows.reduce((t, r) => ({ requests: t.requests + r.requests, cost: t.cost + r.cost_usd }), { requests: 0, cost: 0 });
  const columns: Column<UsageRow>[] = [
    { key: "key", header: by[0]!.toUpperCase() + by.slice(1), cell: (u) => (by === "person" ? <Principal id={u.key} /> : u.label) },
    { key: "requests", header: "Requests", cell: (u) => count(u.requests), width: "fit", align: "right" },
    {
      key: "tokens",
      header: "Tokens (input, output)",
      width: "fill",
      cell: (u) => (
        <div className="flex items-center gap-2">
          <div role="img" aria-label={`${u.input_tokens} input tokens and ${u.output_tokens} output tokens`} className="flex h-2 min-w-24 flex-1 overflow-hidden rounded-full bg-badge">
            <div className="bg-accent" style={{ width: `${(100 * u.input_tokens) / most}%` }} />
            <div className="bg-accent-2" style={{ width: `${(100 * u.output_tokens) / most}%` }} />
          </div>
          <span className="shrink-0 tabular-nums text-muted">{count(u.input_tokens)} · {count(u.output_tokens)}</span>
        </div>
      ),
    },
    { key: "cost", header: "Cost", cell: (u) => money(u.cost_usd), width: "fit", align: "right" },
  ];
  return (
    <Panel
      about={rows.length ? `${count(total.requests)} requests, ${money(total.cost)} in all.` : "Requests, tokens and cost."}
      loading={list.loading && !list.data}
      error={list.error}
      action={
        <div className="flex flex-wrap items-center gap-2">
          <Select aria-label="Group by" className="w-32" value={by} onValueChange={setBy} options={opts(["day", "person", "endpoint"])} />
          <Input aria-label="From date" type="date" className="w-40" value={since} onChange={(e) => setSince(e.target.value)} />
          <Input aria-label="Until date" type="date" className="w-40" value={until} onChange={(e) => setUntil(e.target.value)} />
        </div>
      }
    >
      {rows.length ? <DataTable columns={columns} rows={rows} rowKey={(u) => u.key} /> : <PageEmpty icon={Activity} title="No usage yet">Calls through the gateway are counted here.</PageEmpty>}
    </Panel>
  );
}

function Budgets({ ws }: { ws: string }) {
  const list = useItems<Budget>(ws, "/gateway/budgets");
  const [creating, setCreating] = useState(false);
  const rows = list.data ?? [];
  const columns: Column<Budget>[] = [
    { key: "scope", header: "For", cell: (b) => (b.scope === "person" && b.target ? <Principal id={b.target} /> : b.target ? `${b.scope}: ${b.target}` : "The whole workspace") },
    {
      key: "spent",
      header: "Spent",
      width: "fill",
      cell: (b) => {
        const share = b.amount_usd > 0 ? b.spent_usd / b.amount_usd : 0;
        return (
          <div className="flex items-center gap-2">
            <div className="h-2 min-w-24 flex-1 overflow-hidden rounded-full bg-badge">
              <div className={share >= 0.8 ? "h-full bg-danger" : "h-full bg-accent"} style={{ width: `${Math.min(100, share * 100)}%` }} />
            </div>
            <span className="shrink-0 tabular-nums text-muted">{money(b.spent_usd)} of {money(b.amount_usd)}</span>
          </div>
        );
      },
    },
    { key: "period", header: "Period", cell: (b) => b.period, width: "fit" },
    { key: "action", header: "When spent", cell: (b) => <Badge tone={b.action === "reject" ? "warning" : "neutral"}>{b.action === "reject" ? "refuses calls" : "warns"}</Badge>, width: "fit" },
    { key: "resets", header: "Resets", cell: (b) => <span className="text-muted">{new Date(b.resets_ms).toLocaleDateString()}</span>, width: "fit" },
    { key: "x", header: "", cell: (b) => <Delete label="budget" onClick={() => void remove(ws, `/gateway/budgets/${enc(b.id)}`, "this budget").then((ok) => ok && list.reload())} />, width: "fit", align: "right" },
  ];
  return (
    <Panel about="A limit on spend: it warns, or refuses calls once reached." loading={list.loading && !list.data} error={list.error} action={rows.length > 0 && <Button variant="primary" onClick={() => setCreating(true)}><Plus /> Create budget</Button>}>
      {rows.length ? <DataTable columns={columns} rows={rows} rowKey={(b) => b.id} /> : <PageEmpty icon={Wallet} title="No budgets yet" action={<Button variant="primary" onClick={() => setCreating(true)}><Plus /> Create budget</Button>}>Set a limit before sharing an endpoint widely.</PageEmpty>}
      {creating && <NewBudget ws={ws} onClose={() => setCreating(false)} onMade={() => { setCreating(false); list.reload(); }} />}
    </Panel>
  );
}

function NewBudget({ ws, onClose, onMade }: { ws: string; onClose: () => void; onMade: () => void }) {
  const [scope, setScope] = useState("workspace");
  const [target, setTarget] = useState("");
  const [amount, setAmount] = useState("");
  const [period, setPeriod] = useState("month");
  const [action, setAction] = useState("alert");
  const endpoints = useItems<Endpoint>(ws, "/gateway/endpoints");
  useEffect(() => setTarget(""), [scope]);
  const create = async () => {
    if (await change(ws, "/gateway/budgets", "PUT", "Budget set.", { scope, target: scope === "workspace" ? null : target, amount_usd: Number(amount), period, action })) onMade();
  };
  return (
    <Dialog open onOpenChange={(o) => !o && onClose()}>
      <DialogContent title="Create budget">
        <div className="space-y-3">
          <Field label="For"><Select aria-label="Scope" value={scope} onValueChange={setScope} options={opts(["workspace", "person", "endpoint"])} /></Field>
          {scope === "person" && <Field label="Person or group"><PrincipalField onChange={setTarget} /></Field>}
          {scope === "endpoint" && <Field label="Endpoint"><Select aria-label="Target" value={target} onValueChange={setTarget} options={(endpoints.data ?? []).map((e) => ({ value: e.id, label: e.name }))} placeholder="Choose an endpoint" /></Field>}
          <Field label="Amount (USD)"><Input aria-label="Amount USD" type="number" min="0" value={amount} onChange={(e) => setAmount(e.target.value)} /></Field>
          <Field label="Every"><Select aria-label="Period" value={period} onValueChange={setPeriod} options={opts(["day", "week", "month"])} /></Field>
          <Field label="When it is spent"><Select aria-label="Action" value={action} onValueChange={setAction} options={[{ value: "alert", label: "Warn" }, { value: "reject", label: "Refuse calls" }]} /></Field>
        </div>
        <DialogFooter>
          <Button variant="ghost" onClick={onClose}>Cancel</Button>
          <Button variant="primary" disabled={!amount || (scope !== "workspace" && !target)} onClick={() => void create()}>Create budget</Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}

function Traces({ ws }: { ws: string }) {
  const list = useItems<Trace>(ws, "/gateway/traces?limit=100");
  const rows = list.data ?? [];
  const columns: Column<Trace>[] = [
    { key: "at", header: "When", cell: (t) => <span title={new Date(t.at_ms).toLocaleString()}>{when(t.at_ms)}</span>, width: "fit" },
    { key: "who", header: "Who", cell: (t) => <Principal id={t.person} /> },
    { key: "endpoint", header: "Endpoint", cell: (t) => t.endpoint, width: "fill" },
    { key: "status", header: "Status", cell: (t) => t.status, width: "fit" },
    { key: "tokens", header: "Tokens", cell: (t) => count(t.input_tokens + t.output_tokens), width: "fit", align: "right" },
    { key: "cost", header: "Cost", cell: (t) => money(t.cost_usd), width: "fit", align: "right" },
    { key: "latency", header: "Took", cell: (t) => `${count(t.latency_ms)} ms`, width: "fit", align: "right" },
    { key: "trace", header: "", cell: (t) => <a className="text-accent hover:underline" href={`/mlflow-view/${enc(`traces/${t.mlflow_trace_id}`)}`}>Trace</a>, width: "fit", align: "right" },
  ];
  return (
    <Panel about="The last 100 calls." loading={list.loading && !list.data} error={list.error}>
      {rows.length ? <DataTable columns={columns} rows={rows} rowKey={(t) => t.id} /> : <PageEmpty icon={ReceiptText} title="No calls yet">Each call through the gateway shows here, with its trace.</PageEmpty>}
    </Panel>
  );
}

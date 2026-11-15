import { useEffect, useState } from "react";
import { Button, Checkbox, Input, Page, Select, Textarea } from "@/design";
import { ApiError, search } from "@/api";
import { chat, functions, mock, models, request, type Message, type Model, type Tool } from "./client";

type Answer = { id: string; prompt: string; model: string; text: string; tokens?: number; cost?: number; latency: number; trace?: string; calls: string[] };
export function Playground({ ws }: { ws: string }) {
  const [available, setAvailable] = useState<Model[]>([]); const [tools, setTools] = useState<Tool[]>([]);
  const [model, setModel] = useState(""); const [second, setSecond] = useState(""); const [compare, setCompare] = useState(false);
  const [prompt, setPrompt] = useState(""); const [system, setSystem] = useState(""); const [temperature, setTemperature] = useState("0.7"); const [maxTokens, setMaxTokens] = useState("1024");
  const [answers, setAnswers] = useState<Answer[]>([]); const [enabled, setEnabled] = useState<string[]>([]); const [showTools, setShowTools] = useState(false);
  const [loading, setLoading] = useState(true); const [running, setRunning] = useState(false); const [error, setError] = useState("");
  useEffect(() => { let live = true; setLoading(true); Promise.all([models(ws), functions(ws)]).then(([m, f]) => { if (!live) return; const a = m.data.filter((x) => x.kind === "chat"); setAvailable(a); setModel(a[0]?.id ?? ""); setSecond(a[1]?.id ?? a[0]?.id ?? ""); setTools(f.items); }).catch((e: unknown) => { if (live) setError(message(e)); }).finally(() => { if (live) setLoading(false); }); return () => { live = false; }; }, [ws]);
  async function submit(text: string) {
    if (!text.trim() || !model || running) return;
    setRunning(true); setError(""); setPrompt("");

    const sendOne = async (name: string) => {
      const start = Date.now(); const id = crypto.randomUUID(); let result = ""; let roundText = ""; let tokens: number | undefined; let cost: number | undefined; let trace: string | undefined;
      setAnswers((old) => [...old, { id, prompt: text, model: name, text: "", latency: 0, calls: [] }]);
      const calls = new Map<number, { id: string; name: string; arguments: string }>();
      const history: Message[] = answers.filter((x) => x.model === name).flatMap((x) => [{ role: "user" as const, content: x.prompt }, { role: "assistant" as const, content: x.text }]);
      const messages: Message[] = [...(system ? [{ role: "system" as const, content: system }] : []), ...history, { role: "user", content: text }];
      const selected = tools.filter((t) => enabled.includes(t.name));
      const schemas = selected.map((t, index) => ({ type: "function", function: { name: `tool_${index}`, description: `${t.name}: ${t.description}`, parameters: t.input_schema } }));
      const invoke = async () => chat(ws, { model: name, messages, stream: true, temperature: Number(temperature), max_tokens: Number(maxTokens), ...(schemas.length ? { tools: schemas } : {}) }, (chunk) => {
        const delta = chunk.choices?.[0]?.delta; result += delta?.content ?? ""; roundText += delta?.content ?? "";
        for (const part of delta?.tool_calls ?? []) { const call = calls.get(part.index) ?? { id: "", name: "", arguments: "" }; call.id += part.id ?? ""; call.name += part.function?.name ?? ""; call.arguments += part.function?.arguments ?? ""; calls.set(part.index, call); }
        setAnswers((old) => old.map((a) => a.id === id ? { ...a, text: result, latency: Date.now() - start } : a));
        tokens = chunk.usage?.total_tokens ?? (chunk.usage ? (chunk.usage.prompt_tokens ?? 0) + (chunk.usage.completion_tokens ?? 0) : tokens); cost = chunk.usage?.cost_usd ?? cost; trace = chunk.trace_id ?? trace;
      });
      await invoke(); const labels: string[] = [];
      for (let round = 0; calls.size && round < 4; round++) {
        const pending = [...calls.values()];
        messages.push({ role: "assistant", content: roundText, tool_calls: pending.map((c) => ({ id: c.id, type: "function", function: { name: c.name, arguments: c.arguments } })) });
        for (const c of pending) {
          const index = /^tool_(\d+)$/.exec(c.name); const selectedTool = index ? selected[Number(index[1])] : undefined;
          if (!selectedTool) throw new Error("The model requested a tool that was not enabled.");
          const hits = mock() ? [] : await search(ws, { kind: "function", q: selectedTool.name.split(".").pop() }); const found = hits.find((h) => h.path === selectedTool.name);
          const functionId = mock() ? selectedTool.name : found?.id;
          if (!functionId) throw new Error(`Cannot find the selected function ${selectedTool.name}.`);
          const value = await request<unknown>(ws, `/functions/${encodeURIComponent(functionId)}/call`, "POST", { arguments: JSON.parse(c.arguments), wait_s: 60 });
          labels.push(selectedTool.name); messages.push({ role: "tool", tool_call_id: c.id, content: JSON.stringify(value) });
        }
        calls.clear(); roundText = ""; await invoke();
      }
      if (calls.size) throw new Error("The model requested too many tool calls. Try a simpler request.");
      setAnswers((old) => old.map((a) => a.id === id ? { ...a, text: result, tokens, cost, latency: Date.now() - start, trace, calls: labels } : a));
    };
    try { await Promise.all((compare ? [model, second] : [model]).map(sendOne)); } catch (e) { setError(message(e)); } finally { setRunning(false); }
  }
  const opts = available.map((m) => ({ value: m.id, label: m.id }));
  return <Page title="Playground"><div className="flex max-w-5xl flex-col gap-4 p-4">
    {loading ? <p>Loading models…</p> : available.length === 0 ? !error && <p className="text-muted">No chat endpoints are available to you. Ask a workspace admin for access.</p> : <>
      <div className="flex flex-wrap gap-2"><Select aria-label="Endpoint" value={model} onValueChange={setModel} options={opts} className="w-48" /><Button variant="secondary" onClick={() => setCompare(!compare)}>{compare ? "Stop comparing" : "Compare"}</Button>{compare && <Select aria-label="Compare endpoint" value={second} onValueChange={setSecond} options={opts} className="w-48" />}<Button variant="secondary" onClick={() => setShowTools(!showTools)}>Tools</Button><Button variant="ghost" onClick={() => setAnswers([])}>Clear thread</Button></div>
      {available.some((m) => m.budget_left_usd !== null && m.budget_left_usd <= 0) && <p>One of your endpoint budgets is exhausted.</p>}
      {showTools && <section className="flex flex-col gap-2 rounded-md border border-border p-3"><h2>Tools available to you</h2>{tools.length === 0 && <p className="text-muted">No functions are available.</p>}{tools.map((t) => <Checkbox key={t.name} label={`${t.name} — ${t.description}`} checked={enabled.includes(t.name)} onChange={(e) => setEnabled((v) => e.target.checked ? [...v, t.name] : v.filter((n) => n !== t.name))} />)}</section>}
      <div className="grid gap-3 md:grid-cols-3"><label>System prompt<Textarea value={system} onChange={(e) => setSystem(e.target.value)} /></label><label>Temperature<Input type="number" min="0" max="2" step="0.1" value={temperature} onChange={(e) => setTemperature(e.target.value)} /></label><label>Max tokens<Input type="number" min="1" value={maxTokens} onChange={(e) => setMaxTokens(e.target.value)} /></label></div>
      <div className={compare ? "grid gap-3 md:grid-cols-2" : "flex flex-col gap-3"}>{answers.map((a) => <article key={a.id} className="rounded-md border border-border p-3"><p className="text-xs text-muted">{a.model}</p><p className="whitespace-pre-wrap">{a.prompt}</p><p className="whitespace-pre-wrap">{a.text}</p>{a.calls.map((c) => <p key={c}>Called {c}</p>)}<p className="text-xs text-muted">{a.tokens === undefined ? "Tokens unavailable" : `${a.tokens} tokens`} · {a.cost === undefined ? "Cost unavailable" : `$${a.cost.toFixed(4)}`} · {a.latency} ms</p><div className="flex gap-2"><Button variant="ghost" size="sm" onClick={() => navigator.clipboard.writeText(a.text)}>Copy</Button><Button variant="ghost" size="sm" onClick={() => void submit(a.prompt)}>Regenerate</Button>{a.trace && <a href={`/mlflow-view/${encodeURIComponent(`traces/${a.trace}`)}`}>View trace</a>}</div></article>)}</div>
      <Textarea aria-label="Message" placeholder="Type a message" value={prompt} onChange={(e) => setPrompt(e.target.value)} /><Button disabled={running || !prompt.trim()} onClick={() => void submit(prompt)}>{running ? "Sending…" : "Send"}</Button>
      <details><summary>Call from code</summary><pre className="overflow-auto text-xs">{`from openai import OpenAI\nclient = OpenAI(base_url="${location.origin}/api/v1/workspaces/${ws}/gateway/v1", api_key="YOUR_LOAMZ_TOKEN")\nclient.chat.completions.create(model="${model}", messages=[{"role":"user", "content":"Hello"}])`}</pre></details>
    </>}{error && <p role="alert">{error}</p>}</div></Page>;
}
function message(e: unknown) { if (e instanceof ApiError && e.status === 429) return "This budget is exhausted. Wait for it to reset or ask an admin."; if (e instanceof ApiError && (e.status === 403 || e.status === 404)) return "You cannot use this endpoint. Ask a workspace admin for access."; return e instanceof Error ? e.message : "Something went wrong."; }

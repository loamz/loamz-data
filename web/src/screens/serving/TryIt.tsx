import { Send } from "lucide-react";
import { useState } from "react";
import * as api from "@/api";
import { Button, Textarea, cn } from "@/design";
import { invocationExample } from "./example";
import type { ServingState } from "./state";

const seconds = (ms: number) => (ms >= 1000 ? `${(ms / 1000).toFixed(1)} s` : `${ms} ms`);

/** Send one request through the endpoint and show what came back, with its status and time. */
export function TryIt({ ws, id, state, signature, onSent }: { ws: string; id: string; state: ServingState; signature?: unknown; onSent: () => void }) {
  const [text, setText] = useState(() => invocationExample(signature));
  const [sending, setSending] = useState(false);
  const [problem, setProblem] = useState("");
  const [answer, setAnswer] = useState<api.ServingAnswer | null>(null);

  async function send() {
    setProblem("");
    setAnswer(null);
    try {
      const value: unknown = JSON.parse(text);
      if (value === null || typeof value !== "object" || Array.isArray(value)) throw new Error("not an object");
    } catch {
      setProblem("The request must be a JSON object, for example {\"dataframe_records\": [{…}]}, {\"dataframe_split\": {…}} or {\"inputs\": […]}.");
      return;
    }
    setSending(true);
    try {
      setAnswer(await api.servingInvoke(ws, id, text));
    } catch (e) {
      setProblem((e as Error).message);
    } finally {
      setSending(false);
      onSent();
    }
  }
  const ok = answer !== null && answer.status >= 200 && answer.status < 300;
  return (
    <div className="flex max-w-3xl flex-col gap-3">
      <label className="flex flex-col gap-1">
        <span className="text-xs font-medium">Request</span>
        <Textarea aria-label="Request" className="min-h-40 font-mono text-xs" spellCheck={false} value={text} onChange={(e) => setText(e.target.value)} />
        <span className="text-xs text-muted">A JSON object with dataframe_split, dataframe_records or inputs.</span>
      </label>
      {state === "stopped" && <p className="text-sm text-muted">This endpoint is stopped. Sending wakes it, and that can take up to 60 seconds.</p>}
      <div>
        <Button variant="primary" onClick={() => void send()} disabled={sending}>
          <Send /> {sending ? "Sending…" : "Send"}
        </Button>
      </div>
      {problem && <p role="alert" className="text-sm text-danger">{problem}</p>}
      {answer && (
        <section aria-label="Answer" className="flex flex-col gap-1">
          <p className="text-sm">
            <span className={cn("font-medium", ok ? "text-success" : "text-danger")}>{answer.status}</span>
            <span className="text-muted"> · {seconds(answer.ms)}</span>
          </p>
          {answer.refused ? (
            <p role="alert" className="text-sm text-danger">{answer.text}</p>
          ) : (
            <pre className="scroll-area max-h-96 overflow-auto rounded-md border border-border bg-background/50 p-3 font-mono text-xs">{answer.text || "(empty answer)"}</pre>
          )}
        </section>
      )}
    </div>
  );
}

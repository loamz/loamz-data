import { Code2, Loader2 } from "lucide-react";
import { useEffect, useState } from "react";
import * as api from "@/api";
import { Button, Page, PageEmpty } from "@/design";

/** Opening a session replaces the person's cookie, so two calls at once could leave the browser holding the older one. Calls that overlap
 * (React runs effects twice while developing, and a person can click twice) share one request. */
const opening = new Map<string, Promise<api.EditorSession>>();
function open(ws: string): Promise<api.EditorSession> {
  const running = opening.get(ws);
  if (running) return running;
  const call = api.openEditor(ws).finally(() => setTimeout(() => opening.delete(ws), 1500));
  opening.set(ws, call);
  return call;
}

/** The Workspace: the person's own code editor (VS Code in the browser), started for them when they open it and reached only through the
 * Data server's say-so. It knows who they are; see docs/proposals/0010-workspace-and-git.md. */
export function Workspace({ ws }: { ws: string; me?: unknown }) {
  const [session, setSession] = useState<api.EditorSession | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [attempt, setAttempt] = useState(0);

  useEffect(() => {
    let live = true;
    let timer: ReturnType<typeof setTimeout> | undefined;
    const again = () => {
      open(ws).then(
        (s) => {
          if (!live) return;
          setSession(s);
          setError(null);
          if (s.state === "starting") timer = setTimeout(again, 2000);
        },
        (e: unknown) => {
          if (live) setError(e instanceof Error ? e.message : "The editor could not be opened.");
        },
      );
    };
    setSession(null);
    again();
    return () => {
      live = false;
      if (timer) clearTimeout(timer);
    };
  }, [ws, attempt]);

  if (error || session?.state === "failed") {
    return (
      <Page title="Workspace">
        <PageEmpty icon={Code2} title="Your editor could not be started" action={<Button onClick={() => setAttempt((n) => n + 1)}>Try again</Button>}>
          {error ?? "The editor service did not start. Ask an administrator to check it."}
        </PageEmpty>
      </Page>
    );
  }
  if (!session || session.state === "starting") {
    return (
      <div className="flex h-full items-center justify-center gap-2 text-sm text-muted">
        <Loader2 className="animate-spin" aria-hidden /> Starting your editor…
      </div>
    );
  }
  return <iframe title={`Workspace editor for ${ws}`} src={`${session.url}?folder=/home/workspace`} className="h-full w-full border-0 bg-background" allow="clipboard-read; clipboard-write; fullscreen" />;
}

export default Workspace;

import { useEffect, useRef } from "react";
import { Bot } from "lucide-react";
import { signOut, token } from "@/auth";
import { PageEmpty } from "@/design";
import type { Route } from "@/route";
import { readFrameTokens } from "@/theme";

/** Where the Agents web app is served. */
export const agentsConsoleUrl: string | null =
  ((import.meta.env.VITE_AGENTS_CHAT_URL as string | undefined) ?? "").replace(/\/$/, "") || null;

/** Maps a Data console route in the Agents area to the matching route in the Next.js Agents console. */
export function agentConsolePath(route: Route): string {
  if (route.screen === "agents") {
    if (route.view === "chat") return "/chat";
    if (route.view === "tools") return "/connections";
    if (route.view === "runs") return "/runs";
    if (route.view === "settings") return "/settings";
    if (route.view === "skills") return "/skills";
    return route.id ? `/agents?id=${encodeURIComponent(route.id)}` : "/agents";
  }
  if (route.screen === "knowledge") {
    return route.id ? `/knowledge?id=${encodeURIComponent(route.id)}` : "/knowledge";
  }
  if (route.screen === "workflows") {
    if (!route.id && route.tab === "approvals") return "/approvals";
    if (route.run) return `/workflows/run?id=${encodeURIComponent(route.run)}`;
    return route.id ? `/workflows?id=${encodeURIComponent(route.id)}` : "/workflows";
  }
  return "/agents";
}

/** Frames the Rust Agents console (Next.js) at `path`, handing it the workspace and token via `agents-ready`/`agents-token`. */
export function AgentFrame({
  ws,
  path,
  title = "Agents",
}: {
  ws: string;
  path: string;
  title?: string;
}) {
  const frame = useRef<HTMLIFrameElement>(null);

  useEffect(() => {
    if (!agentsConsoleUrl) return;
    const origin = new URL(agentsConsoleUrl, location.href).origin;
    let ready = false;
    const hand = async () => {
      const access = await token();
      if (access && ready) {
        frame.current?.contentWindow?.postMessage(
          {
            loamz: "agents-token",
            token: access,
            workspace: ws,
            dark: document.documentElement.classList.contains("dark"),
            tokens: readFrameTokens(),
          },
          origin,
        );
      }
    };
    const heard = (e: MessageEvent) => {
      if (e.origin !== origin || e.source !== frame.current?.contentWindow) return;
      const said = (e.data as { loamz?: string } | null)?.loamz;
      if (said === "agents-ready") {
        ready = true;
        void hand();
      }
      if (said === "agents-sign-out") void signOut();
    };
    window.addEventListener("message", heard);
    const again = setInterval(() => void hand(), 30_000);
    const theme = new MutationObserver(() => void hand());
    theme.observe(document.documentElement, { attributes: true, attributeFilter: ["class"] });
    return () => {
      window.removeEventListener("message", heard);
      clearInterval(again);
      theme.disconnect();
    };
  }, [ws, path]);

  if (!agentsConsoleUrl) {
    return (
      <div className="flex h-full items-center justify-center p-6">
        <PageEmpty icon={Bot} title="Agents console is not configured">
          Set <code>VITE_AGENTS_CHAT_URL</code> to the Agents console origin to enable {title}.
        </PageEmpty>
      </div>
    );
  }

  return (
    <div className="boxed h-full">
      <iframe
        ref={frame}
        title={title}
        src={`${agentsConsoleUrl}${path}`}
        allow="microphone; clipboard-write"
        className="h-full w-full border-0 bg-transparent"
      />
    </div>
  );
}

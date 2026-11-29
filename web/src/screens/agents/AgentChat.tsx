import { useEffect, useRef } from "react";
import { signOut, token } from "@/auth";
import { readFrameTokens } from "@/theme";

/** Where the Agents web app is served. Unset, there is no Chat entry and an agent's own page keeps its small box. */
export const agentsChatUrl: string | null = ((import.meta.env.VITE_AGENTS_CHAT_URL as string | undefined) ?? "").replace(/\/$/, "") || null;

/** The Agents app's own chat, framed. It is another origin: it gets this person's token and the workspace by message, and nothing else. */
export function AgentChat({ ws }: { ws: string }) {
  const frame = useRef<HTMLIFrameElement>(null);
  useEffect(() => {
    if (!agentsChatUrl) return;
    const origin = new URL(agentsChatUrl, location.href).origin;
    let ready = false;
    const hand = async () => {
      const access = await token();
      if (access && ready) frame.current?.contentWindow?.postMessage({ loamz: "agents-token", token: access, workspace: ws, dark: document.documentElement.classList.contains("dark"), tokens: readFrameTokens() }, origin);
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
    // The token is short-lived: hand it over again well within its life. `token()` renews it when it is close to running out.
    const again = setInterval(() => void hand(), 30_000);
    const theme = new MutationObserver(() => void hand());
    theme.observe(document.documentElement, { attributes: true, attributeFilter: ["class"] });
    return () => {
      window.removeEventListener("message", heard);
      clearInterval(again);
      theme.disconnect();
    };
  }, [ws]);
  if (!agentsChatUrl) return null;
  // `boxed`: the framed page draws its own sidebar and inner box, so the panel around it is the frame's colour.
  return (
    <div className="boxed h-full">
      <iframe ref={frame} title="Agents chat" src={`${agentsChatUrl}/`} allow="microphone; clipboard-write" className="h-full w-full border-0 bg-transparent" />
    </div>
  );
}

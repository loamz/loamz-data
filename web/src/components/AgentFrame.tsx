import { useEffect, useState } from "react";
import { Bot } from "lucide-react";
import { signOut, token } from "@/auth";
import { PageEmpty } from "@/design";
import { hrefOf } from "@/route";
import { readFrameTokens } from "@/theme";
import { useAgentsConsole, type ConsoleSignIn } from "./agentsConsole";

/** How often to look whether the person's token was renewed. */
const REFRESH_MS = 30_000;

/** Where the Agents console is served. */
export const agentsConsoleUrl: string | null =
  ((import.meta.env.VITE_AGENTS_CHAT_URL as string | undefined) ?? "").replace(/\/$/, "") || null;

/** The Agents console in a frame, open at `place` in this workspace. */
export function AgentFrame({ ws, place }: { ws: string; place: string }) {
  if (!agentsConsoleUrl) {
    return (
      <div className="flex h-full items-center justify-center p-6">
        <PageEmpty icon={Bot} title="Agents console is not configured">
          Set <code>VITE_AGENTS_CHAT_URL</code> to the Agents console origin to enable Agents.
        </PageEmpty>
      </div>
    );
  }
  return <ConsoleFrame origin={new URL(agentsConsoleUrl, location.href).origin} ws={ws} place={place} />;
}

function ConsoleFrame({ origin, ws, place }: { origin: string; ws: string; place: string }) {
  const agents = useAgentsConsole({
    origin,
    place,
    signIn: useSignIn(ws),
    onPlace: (next) => showPlace(ws, next),
    onSignOut: () => void signOut(),
  });

  return (
    <div className="boxed h-full">
      {agents.state === "failed" && (
        <div className="flex h-full items-center justify-center p-6">
          <PageEmpty icon={Bot} title="The Agents console could not open">
            Check your connection and try again.
          </PageEmpty>
        </div>
      )}
      <iframe
        ref={agents.frame}
        title="Agents"
        src={agents.src}
        allow="microphone; clipboard-write"
        className={agents.state === "failed" ? "hidden" : "h-full w-full border-0 bg-transparent"}
      />
    </div>
  );
}

/** Keeps the address in step with the frame, so that a reload and a shared link open the same place. */
function showPlace(ws: string, place: string): void {
  const address = hrefOf({ screen: "agents", ws, place });
  if (address === location.pathname + location.search) return;
  history.replaceState(history.state, "", address);
  dispatchEvent(new PopStateEvent("popstate"));
}

/** Who is signed in and how the page looks, for the frame; renewed with the token and when the theme changes. */
function useSignIn(ws: string): ConsoleSignIn | null {
  const [signIn, setSignIn] = useState<ConsoleSignIn | null>(null);

  useEffect(() => {
    let left = false;
    const renew = async () => {
      const access = await token();
      if (!access || left) return;
      setSignIn({ token: access, workspace: ws, dark: document.documentElement.classList.contains("dark"), tokens: readFrameTokens() });
    };

    void renew();
    const timer = setInterval(() => void renew(), REFRESH_MS);
    const theme = new MutationObserver(() => void renew());
    theme.observe(document.documentElement, { attributes: true, attributeFilter: ["class"] });

    return () => {
      left = true;
      clearInterval(timer);
      theme.disconnect();
    };
  }, [ws]);

  return signIn;
}

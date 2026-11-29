import { Loader2, LayoutDashboard } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import * as api from "@/api";
import { Page, PageEmpty } from "@/design";
import { hrefOf } from "@/route";
import { supersetOrigin } from "@/site";
import { readFrameTokens } from "@/theme";

/** Superset's bridge sets `btn-primary` background/border to `--loamz-accent-2` with dark text, so use a calm neutral instead of bright orange. */
function postSupersetTokens(el: HTMLIFrameElement | null, origin: string) {
  const tokens = { ...readFrameTokens(), "--loamz-accent-2": "#e2e4ea" };
  el?.contentWindow?.postMessage({ loamz: "superset-tokens", tokens }, origin);
}

/** Superset's own screens (dashboards and SQL Lab) inside the console, the way MLflow's are (see MlflowView). The page is Superset's, served by
 * the Data server's door at `/superset-ui/` on its own address to this person's cookie; where you are in it is kept in this page's address, so
 * the back button, a reload and a shared link come back to the same place. */
export function DashboardsView({ ws, to, viewer }: { ws: string; to: string; viewer?: boolean }) {
  const [state, setState] = useState<"opening" | { src: string } | { error: string }>("opening");
  const frame = useRef<HTMLIFrameElement>(null);
  // Where the frame opens. A viewer starts at the list of dashboards: Superset's Home also lists charts, which are only the parts of a dashboard.
  // The frame opens again whenever the console asks for a place the frame did not report itself (a sidebar click), even one it opened at
  // before: `n` counts the asks.
  const [first, setFirst] = useState(() => ({ to: to || (viewer ? "dashboard/list/" : ""), n: 0 }));
  const asked = useRef(to);
  const reported = useRef<string | null>(null);
  useEffect(() => {
    const fromFrame = to === asked.current || to === reported.current;
    asked.current = to;
    if (!fromFrame) setFirst((f) => ({ to, n: f.n + 1 }));
  }, [to]);
  const origin = supersetOrigin(ws);
  useEffect(() => {
    const say = (message: Record<string, unknown>) => frame.current?.contentWindow?.postMessage(message, origin);
    const isDark = () => document.documentElement.classList.contains("dark");
    let dark = isDark();
    const watch = new MutationObserver(() => {
      if (isDark() === dark) return;
      dark = isDark();
      say({ loamz: "superset-tokens", tokens: { ...readFrameTokens(), "--loamz-accent-2": "#e2e4ea" } });
      say({ loamz: "superset-theme", dark });
    });
    watch.observe(document.documentElement, { attributes: true, attributeFilter: ["class"] });
    const heard = (e: MessageEvent) => {
      const d = e.data as { loamz?: string; path?: string } | null;
      if (e.origin !== origin || e.source !== frame.current?.contentWindow) return;
      if (d?.loamz === "superset-ready") {
        postSupersetTokens(frame.current, origin);
        return;
      }
      if (d?.loamz !== "superset-place" || typeof d.path !== "string") return;
      const nextTo = d.path.replace(/^\/superset-ui\/?/, "");
      reported.current = nextTo;
      document.title = nextTo.startsWith("sqllab") ? "SQL editor · Loamz Data" : "Dashboards · Loamz Data";
      const nextHref = hrefOf({ screen: "dashboards", ws, to: nextTo });
      if (nextHref !== `${location.pathname}${location.search}${location.hash}`) {
        history.replaceState(history.state, "", nextHref);
        dispatchEvent(new PopStateEvent("popstate"));
      }
    };
    window.addEventListener("message", heard);
    let live = true;
    let renew: ReturnType<typeof setTimeout> | undefined;
    const open = (firstTime: boolean) =>
      api.openSupersetUi(ws).then(
        ({ ticket, expires_ms }) => {
          if (!live) return;
          if (firstTime) {
            setState({ src: `${origin}/superset-ui/exchange?ticket=${encodeURIComponent(ticket)}&dark=${dark}${first.to ? `&to=${encodeURIComponent(first.to)}` : ""}` });
          } else {
            say({ loamz: "superset-ticket", ticket });
          }
          renew = setTimeout(() => void open(false), Math.max(60_000, expires_ms - Date.now() - 30 * 60_000));
        },
        (e: unknown) => {
          if (firstTime && live) setState({ error: e instanceof Error ? e.message : "Dashboards could not be opened." });
          else if (live) renew = setTimeout(() => void open(false), 60_000);
        },
      );
    setState("opening");
    void open(true);
    return () => {
      live = false;
      clearTimeout(renew);
      window.removeEventListener("message", heard);
      watch.disconnect();
    };
  }, [ws, origin, first]);

  if (state !== "opening" && "error" in state) {
    return (
      <Page title="Dashboards">
        <PageEmpty icon={LayoutDashboard} title="Dashboards could not be opened">
          {state.error}
        </PageEmpty>
      </Page>
    );
  }
  return (
    <div className="flex h-full min-h-0 flex-col">
      <div className="relative min-h-0 flex-1">
        {state === "opening" ? (
          <div className="flex h-full items-center justify-center gap-2 text-sm text-muted">
            <Loader2 className="animate-spin" aria-hidden /> Opening dashboards…
          </div>
        ) : (
          <iframe
            ref={frame}
            title="Analytics"
            onLoad={() => postSupersetTokens(frame.current, origin)}
            src={"src" in state ? state.src : undefined}
            className="absolute inset-0 h-full w-full border-0 bg-background"
          />
        )}
      </div>
    </div>
  );
}

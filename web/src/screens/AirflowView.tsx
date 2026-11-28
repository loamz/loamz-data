import { Loader2, Workflow } from "lucide-react";
import { useEffect, useMemo, useRef, useState } from "react";
import * as api from "@/api";
import { Page, PageEmpty } from "@/design";
import { hrefOf } from "@/route";
import { airflowOrigin } from "@/site";
import { postFrameTokens, readFrameTokens } from "@/theme";

/** Airflow's own screens (pipelines) inside the console, the way MLflow's are (see MlflowView). The page is Airflow's, served by the Data server's
 * door at `/airflow-ui/` on its own address to this person's cookie; where you are in it is kept in this page's address, so the back button, a
 * reload and a shared link come back to the same place. */
export function AirflowView({ ws, to }: { ws: string; to: string }) {
  const [state, setState] = useState<"opening" | { src: string } | { error: string }>("opening");
  const frame = useRef<HTMLIFrameElement>(null);
  const first = useMemo(() => to, [ws]); // eslint-disable-line react-hooks/exhaustive-deps
  const origin = airflowOrigin(ws);
  useEffect(() => {
    const say = (message: Record<string, unknown>) => frame.current?.contentWindow?.postMessage(message, origin);
    const isDark = () => document.documentElement.classList.contains("dark");
    let dark = isDark();
    const watch = new MutationObserver(() => {
      if (isDark() === dark) return;
      dark = isDark();
      say({ loamz: "airflow-tokens", tokens: readFrameTokens() });
      say({ loamz: "airflow-theme", dark });
    });
    watch.observe(document.documentElement, { attributes: true, attributeFilter: ["class"] });
    const heard = (e: MessageEvent) => {
      const d = e.data as { loamz?: string; path?: string } | null;
      if (e.origin !== origin || e.source !== frame.current?.contentWindow) return;
      if (d?.loamz === "airflow-ready") {
        postFrameTokens(frame.current, "airflow", origin);
        return;
      }
      if (d?.loamz !== "airflow-place" || typeof d.path !== "string") return;
      document.title = "Pipelines · Loamz Data";
      history.replaceState(history.state, "", hrefOf({ screen: "pipelines-airflow", ws, to: d.path.replace(/^\/airflow-ui\/?/, "") }));
    };
    window.addEventListener("message", heard);
    let live = true;
    let renew: ReturnType<typeof setTimeout> | undefined;
    const open = (firstTime: boolean) =>
      api.openAirflowUi(ws).then(
        ({ ticket, expires_ms }) => {
          if (!live) return;
          if (firstTime) {
            setState({ src: `${origin}/airflow-ui/exchange?ticket=${encodeURIComponent(ticket)}&dark=${dark}${first ? `&to=${encodeURIComponent(first)}` : ""}` });
          } else {
            say({ loamz: "airflow-ticket", ticket });
          }
          renew = setTimeout(() => void open(false), Math.max(60_000, expires_ms - Date.now() - 30 * 60_000));
        },
        (e: unknown) => {
          if (firstTime && live) setState({ error: e instanceof Error ? e.message : "Pipelines could not be opened." });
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
      <Page title="Pipelines">
        <PageEmpty icon={Workflow} title="Pipelines could not be opened">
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
            <Loader2 className="animate-spin" aria-hidden /> Opening pipelines…
          </div>
        ) : (
          <iframe ref={frame} title="Pipelines" onLoad={() => postFrameTokens(frame.current, "airflow", origin)} src={"src" in state ? state.src : undefined} className="absolute inset-0 h-full w-full border-0 bg-background" />
        )}
      </div>
    </div>
  );
}

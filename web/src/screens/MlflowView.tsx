import { Activity, Loader2, MessageCircle } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import * as api from "@/api";
import { Body, Button, Page, PageEmpty } from "@/design";
import { useLoad } from "@/hooks";
import { go, hrefOf, PLAYGROUND } from "@/route";
import { mlflowOrigin } from "@/site";
import { postFrameTokens, readFrameTokens } from "@/theme";
import { firstExperiment, getExperiment, resolveCatalogObject } from "./ai/api";

/** MLflow tells an experiment for building agents (GenAI) from one for training models by a tag; it opens on Traces or on Runs. */
export type Kind = "genai" | "training";
const FIRST: Record<Kind, string> = { genai: "traces", training: "runs" };
export const kindOf = (tags: { key: string; value: string }[] = []): Kind =>
  tags.some((t) => t.key === "mlflow.experimentKind" && t.value === "genai_development") ? "genai" : "training";

/** An experiment of the catalog, opened straight into MLflow's own screens (Runs first), as Databricks does. */
export function MlflowExperiment({ ws, id }: { ws: string; id: string }) {
  const found = useLoad(async () => {
    const { name } = await resolveCatalogObject(ws, id, "experiment");
    const { experiment } = await getExperiment(ws, name);
    return { id: experiment.experiment_id, kind: kindOf(experiment.tags) };
  }, `${ws}:${id}`);
  if (found.error && !found.data) {
    return (
      <Page title="Not found" onBack={() => go({ screen: "experiments", ws })}>
        <PageEmpty icon={Activity} title="This experiment isn't here, or you can't see it">
          {found.error.message}
        </PageEmpty>
      </Page>
    );
  }
  if (!found.data) {
    return (
      <Body>
        <p className="text-sm text-muted">Opening experiment…</p>
      </Body>
    );
  }
  return <MlflowView ws={ws} to={`experiments/${found.data.id}/${FIRST[found.data.kind]}`} />;
}

/** MLflow's router keeps the workspace in the query of the address it shows (inside the `#`): put ours there unless the place already names one. */
function inWorkspace(place: string, ws: string): string {
  if (/[?&]workspace=/.test(place)) return place;
  return `${place}${place.includes("?") ? "&" : "?"}workspace=${encodeURIComponent(ws)}`;
}

/** MLflow's own screens (traces, runs, comparison, versions, and its Playground) inside the console. The page is MLflow's, served by the Data
 * server's door at `/mlflow-ui/` to this person's cookie, so everything it shows has been through the same checks as our own pages. Where you are
 * in it is kept in this page's address, so the back button, a reload and a shared link come back to the same place. The place `PLAYGROUND` is
 * MLflow's Playground in an experiment (it has no page of its own): the one you can see, or a note on how to get one. */
export function MlflowView({ ws, to }: { ws: string; to: string }) {
  // The frame moves itself and says where it is (`said`), which this page's address then follows; an address that is not where the frame said it
  // is (the sidebar's MLflow or Playground, a link) asks for a frame at that place.
  const [ask, setAsk] = useState({ to, n: 0 });
  const said = useRef(to);
  useEffect(() => {
    if (to === said.current) return;
    said.current = to;
    setAsk((a) => ({ to, n: a.n + 1 }));
  }, [to]);
  const asked = ask.to;
  const place = useLoad(async () => {
    if (asked !== PLAYGROUND) return asked;
    const id = await firstExperiment(ws);
    return id ? `experiments/${id}/playground` : null;
  }, `${ws}:${ask.n}`);
  if (place.error && !place.data) {
    return (
      <Page title="MLflow">
        <PageEmpty icon={Activity} title="MLflow could not be opened">
          {place.error.message}
        </PageEmpty>
      </Page>
    );
  }
  if (place.data === undefined) {
    return (
      <div className="flex h-full items-center justify-center gap-2 text-sm text-muted">
        <Loader2 className="animate-spin" aria-hidden /> Opening MLflow…
      </div>
    );
  }
  if (place.data === null) {
    return (
      <Page title="Playground">
        <PageEmpty
          icon={MessageCircle}
          title="The Playground works inside an experiment"
          action={<Button onClick={() => go({ screen: "experiments", ws })}>Open experiments</Button>}
        >
          MLflow keeps what you try there (and the prompts you save) with an experiment. Create one in a schema of the Catalog, then open Playground again.
        </PageEmpty>
      </Page>
    );
  }
  return <MlflowFrame key={`${ws}:${ask.n}`} ws={ws} first={place.data} said={said} />;
}

function MlflowFrame({ ws, first, said }: { ws: string; first: string; said: { current: string } }) {
  const [state, setState] = useState<"opening" | { src: string } | { error: string }>("opening");
  const frame = useRef<HTMLIFrameElement>(null);
  // The frame is loaded once, where it was asked to be; after that MLflow moves itself and the address follows.
  const origin = mlflowOrigin(ws);
  useEffect(() => {
    const say = (message: Record<string, unknown>) => frame.current?.contentWindow?.postMessage(message, origin);
    const isDark = () => document.documentElement.classList.contains("dark");
    // MLflow is another origin than this page (so its scripts cannot read our sign-in) and cannot be reached into: it is told things by message.
    // It reads its light or dark once, when it starts, so a change of the console's theme starts it again, where it was.
    let dark = isDark();
    const watch = new MutationObserver(() => {
      if (isDark() === dark) return;
      dark = isDark();
      say({ loamz: "mlflow-tokens", tokens: readFrameTokens() });
      say({ loamz: "mlflow-theme", dark });
    });
    watch.observe(document.documentElement, { attributes: true, attributeFilter: ["class"] });
    // It says where in MLflow the person is, so this page's address (back, reload, a shared link) follows.
    const heard = (e: MessageEvent) => {
      const d = e.data as { loamz?: string; hash?: string } | null;
      if (e.origin !== origin || e.source !== frame.current?.contentWindow) return;
      if (d?.loamz === "mlflow-ready") {
        postFrameTokens(frame.current, "mlflow", origin);
        return;
      }
      if (d?.loamz !== "mlflow-place" || typeof d.hash !== "string") return;
      document.title = "MLflow · Loamz Data";
      said.current = d.hash.replace(/^#\/?/, "");
      history.replaceState(history.state, "", hrefOf({ screen: "mlflow-view", ws, to: said.current }));
    };
    window.addEventListener("message", heard);
    let live = true;
    let renew: ReturnType<typeof setTimeout> | undefined;
    // A ticket opens the page at MLflow's own address; the session it makes lasts 12 hours: make another well before that and hand it to the
    // page, so a screen left open all day does not turn into spinners.
    const open = (firstTime: boolean) =>
      api.openMlflowUi(ws).then(
        ({ ticket, expires_ms }) => {
          if (!live) return;
          if (firstTime) {
            setState({ src: `${origin}/mlflow-ui/exchange?ticket=${encodeURIComponent(ticket)}&dark=${dark}#/${inWorkspace(first, ws)}` });
          } else {
            say({ loamz: "mlflow-ticket", ticket });
          }
          renew = setTimeout(() => void open(false), Math.max(60_000, expires_ms - Date.now() - 30 * 60_000));
        },
        (e: unknown) => {
          if (firstTime && live) setState({ error: e instanceof Error ? e.message : "MLflow could not be opened." });
          else if (live) renew = setTimeout(() => void open(false), 60_000);
        },
      );
    setState("opening");
    void open(true);
    // Grants change while a page is open: look again every few minutes, and when the person comes back to the tab.
    const sync = setInterval(() => void api.syncMlflowUi(ws), 5 * 60_000);
    const back = () => document.visibilityState === "visible" && void api.syncMlflowUi(ws);
    document.addEventListener("visibilitychange", back);
    return () => {
      live = false;
      clearTimeout(renew);
      clearInterval(sync);
      document.removeEventListener("visibilitychange", back);
      window.removeEventListener("message", heard);
      watch.disconnect();
    };
  }, [ws, origin, first, said]);

  if (state !== "opening" && "error" in state) {
    return (
      <Page title="MLflow">
        <PageEmpty icon={Activity} title="MLflow could not be opened">
          {state.error}
        </PageEmpty>
      </Page>
    );
  }
  return (
    <div className="flex h-full min-h-0 flex-col">
      <div className="flex min-h-0 flex-1">
        <div className="relative min-w-0 flex-1">
          {state === "opening" ? (
            <div className="flex h-full items-center justify-center gap-2 text-sm text-muted">
              <Loader2 className="animate-spin" aria-hidden /> Opening MLflow…
            </div>
          ) : (
            <iframe ref={frame} title="MLflow" onLoad={() => postFrameTokens(frame.current, "mlflow", origin)} src={"src" in state ? state.src : undefined} className="absolute inset-0 h-full w-full border-0 bg-background" />
          )}
        </div>
      </div>
    </div>
  );
}

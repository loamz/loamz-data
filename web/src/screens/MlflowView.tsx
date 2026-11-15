import { Activity, Loader2 } from "lucide-react";
import { useEffect, useMemo, useRef, useState } from "react";
import * as api from "@/api";
import { Body, Page, PageEmpty } from "@/design";
import { useLoad } from "@/hooks";
import { go, hrefOf } from "@/route";
import { getExperiment, resolveCatalogObject } from "./ai/api";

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

/** MLflow's own screens (traces, runs, comparison, versions) inside the console. The page is MLflow's, served by the Data server's door at
 * `/mlflow-ui/` to this person's cookie, so everything it shows has been through the same checks as our own pages. Where you are in it is kept in
 * this page's address, so the back button, a reload and a shared link come back to the same place. */
export function MlflowView({ ws, to }: { ws: string; to: string }) {
  const [state, setState] = useState<"opening" | "ready" | { error: string }>("opening");
  const frame = useRef<HTMLIFrameElement>(null);
  // The frame is loaded once, where it was asked to be; after that MLflow moves itself and the address follows.
  const first = useMemo(() => to, [ws]); // eslint-disable-line react-hooks/exhaustive-deps
  useEffect(() => {
    // MLflow keeps its light or dark choice in this browser's storage, which this page shares with the frame: hand it the console's, now and
    // whenever the console changes.
    const hand = () => {
      try {
        localStorage.setItem("_mlflow_dark_mode_toggle_enabled", String(document.documentElement.classList.contains("dark")));
      } catch {
        /* storage blocked: MLflow stays light */
      }
    };
    hand();
    // MLflow reads that choice once, when it starts: so when the console changes, the frame starts again, where it was.
    let dark = document.documentElement.classList.contains("dark");
    const watch = new MutationObserver(() => {
      const now = document.documentElement.classList.contains("dark");
      if (now === dark) return;
      dark = now;
      hand();
      frame.current?.contentWindow?.location.reload();
    });
    watch.observe(document.documentElement, { attributes: true, attributeFilter: ["class"] });
    let live = true;
    let renew: ReturnType<typeof setTimeout> | undefined;
    // The cookie lasts 12 hours: make a new one well before that, so a screen left open all day does not turn into spinners.
    const open = (first: boolean) =>
      api.openMlflowUi(ws).then(
        (expires) => {
          if (!live) return;
          if (first) setState("ready");
          renew = setTimeout(() => void open(false), Math.max(60_000, expires - Date.now() - 30 * 60_000));
        },
        (e: unknown) => {
          if (first && live) setState({ error: e instanceof Error ? e.message : "MLflow could not be opened." });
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
      watch.disconnect();
    };
  }, [ws]);

  const follow = () => {
    const inner = frame.current?.contentWindow;
    if (!inner) return;
    document.title = "MLflow · Loamz Data";
    const here = () => {
      const now = inner.location.hash.replace(/^#\/?/, "");
      history.replaceState(history.state, "", hrefOf({ screen: "mlflow-view", ws, to: now }));
    };
    // MLflow's router moves with `pushState`, which says nothing; watch those calls as well as the events.
    for (const name of ["pushState", "replaceState"] as const) {
      const original = inner.history[name].bind(inner.history) as (...args: unknown[]) => void;
      inner.history[name] = (...args: Parameters<History["pushState"]>) => {
        original(...args);
        here();
      };
    }
    inner.addEventListener("hashchange", here);
    inner.addEventListener("popstate", here);
    here();
  };
  if (typeof state === "object") {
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
            <iframe ref={frame} title="MLflow" src={`/mlflow-ui/#/${inWorkspace(first, ws)}`} onLoad={follow} className="absolute inset-0 h-full w-full border-0 bg-background" />
          )}
        </div>
      </div>
    </div>
  );
}

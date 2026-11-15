import { Activity, ArrowLeft, BarChart3, FlaskConical, Layers, Loader2, ScrollText, Workflow } from "lucide-react";
import { createElement, useEffect, useMemo, useRef, useState } from "react";
import * as api from "@/api";
import { Body, Button, Page, PageEmpty, cn } from "@/design";
import { useLoad } from "@/hooks";
import { go, hrefOf } from "@/route";
import { getExperiment, resolveCatalogObject } from "./ai/api";

/** What an experiment has in MLflow, as a menu beside it (MLflow's own sidebar holds these and the console hides it): the parts that work here. */
const SECTIONS = {
  runs: { label: "Runs", icon: BarChart3 },
  traces: { label: "Traces", icon: Workflow },
  "evaluation-runs": { label: "Evaluation runs", icon: FlaskConical },
  models: { label: "Models", icon: Layers },
  overview: { label: "Overview", icon: Activity },
} as const;
type Section = keyof typeof SECTIONS;

/** MLflow tells an experiment for building agents (GenAI) from one for training models by a tag; the menu and the first page follow it, as
 * MLflow's own "GenAI / Model training" switch does. */
export type Kind = "genai" | "training";
const MENUS: Record<Kind, Section[]> = {
  genai: ["overview", "traces", "evaluation-runs", "runs"],
  training: ["runs", "models", "traces"],
};
const FIRST: Record<Kind, Section> = { genai: "traces", training: "runs" };
export const kindOf = (tags: { key: string; value: string }[] = []): Kind =>
  tags.some((t) => t.key === "mlflow.experimentKind" && t.value === "genai_development") ? "genai" : "training";

/** Where in an experiment a place in MLflow is: `experiments/3/traces?x=1` is experiment 3, section traces. */
function experimentOf(place: string): { id: string; section: string } | null {
  const m = /^experiments\/([^/?]+)(?:\/([^/?]+))?/.exec(place);
  return m?.[1] ? { id: m[1], section: m[2] ?? "" } : null;
}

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
  return <MlflowView ws={ws} to={`experiments/${found.data.id}/${FIRST[found.data.kind]}`} kind={found.data.kind} />;
}

/** MLflow's own screens (traces, runs, comparison, versions) inside the console. The page is MLflow's, served by the Data server's door at
 * `/mlflow-ui/` to this person's cookie, so everything it shows has been through the same checks as our own pages. Where you are in it is kept in
 * this page's address, so the back button, a reload and a shared link come back to the same place. */
export function MlflowView({ ws, to, kind: given }: { ws: string; to: string; kind?: Kind }) {
  const [state, setState] = useState<"opening" | "ready" | { error: string }>("opening");
  const [place, setPlace] = useState(to);
  const frame = useRef<HTMLIFrameElement>(null);
  // Opened by address (a reload, a shared link) the kind is not known yet: ask for the experiment's tags.
  const [learned, setLearned] = useState<Kind | null>(null);
  const experimentId = experimentOf(place)?.id;
  useEffect(() => {
    if (given || !experimentId) return;
    let live = true;
    api
      .mlflowRequest(ws, "GET", "api/2.0/mlflow/experiments/get", { experiment_id: experimentId })
      .then((r) => r.json() as Promise<{ experiment?: { tags?: { key: string; value: string }[] } }>)
      .then((j) => live && setLearned(kindOf(j.experiment?.tags)), () => undefined);
    return () => {
      live = false;
    };
  }, [ws, experimentId, given]);
  // The frame is loaded once, where it was asked to be; after that MLflow moves itself and the address follows.
  const first = useMemo(() => to, [ws]); // eslint-disable-line react-hooks/exhaustive-deps
  useEffect(() => {
    // MLflow keeps its light or dark choice in this browser's storage, which this page shares with the frame: hand it the console's.
    try {
      localStorage.setItem("_mlflow_dark_mode_toggle_enabled", String(document.documentElement.classList.contains("dark")));
    } catch {
      /* storage blocked: MLflow stays light */
    }
    let live = true;
    setState("opening");
    api.openMlflowUi(ws).then(
      () => live && setState("ready"),
      (e: unknown) => live && setState({ error: e instanceof Error ? e.message : "MLflow could not be opened." }),
    );
    return () => {
      live = false;
    };
  }, [ws]);

  const follow = () => {
    const inner = frame.current?.contentWindow;
    if (!inner) return;
    const here = () => {
      const now = inner.location.hash.replace(/^#\/?/, "");
      setPlace(now);
      history.replaceState(history.state, "", hrefOf({ screen: "mlflow-view", ws, to: now }));
    };
    inner.addEventListener("hashchange", here);
    here();
  };
  const goTo = (target: string) => {
    const inner = frame.current?.contentWindow;
    if (inner) inner.location.hash = `#/${target}`;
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
  const inExperiment = experimentOf(place);
  const kind = given ?? learned ?? "training";
  return (
    <div className="flex h-full min-h-0 flex-col">
      <div className="flex h-9 shrink-0 items-center border-b border-border bg-card px-2">
        <Button variant="ghost" size="sm" onClick={() => history.back()}>
          <ArrowLeft /> Back
        </Button>
      </div>
      <div className="flex min-h-0 flex-1">
        {inExperiment && (
          <nav aria-label="Experiment" className="flex w-44 shrink-0 flex-col gap-0.5 border-r border-border bg-card p-2">
            {MENUS[kind].map((key) => (
              <button
                key={key}
                type="button"
                onClick={() => goTo(`experiments/${inExperiment.id}/${key}`)}
                aria-current={inExperiment.section === key ? "page" : undefined}
                className={cn(
                  "flex h-8 cursor-pointer items-center gap-2 rounded-md px-2 text-left text-sm",
                  inExperiment.section === key ? "bg-accent/15 font-medium text-foreground" : "text-muted hover:bg-card-hover hover:text-foreground",
                )}
              >
                {createElement(SECTIONS[key].icon, { className: "size-4 shrink-0", "aria-hidden": true })} {SECTIONS[key].label}
              </button>
            ))}
          </nav>
        )}
        <div className="relative min-w-0 flex-1">
          {state === "opening" ? (
            <div className="flex h-full items-center justify-center gap-2 text-sm text-muted">
              <Loader2 className="animate-spin" aria-hidden /> Opening MLflow…
            </div>
          ) : (
            <iframe ref={frame} title="MLflow" src={`/mlflow-ui/#/${first}`} onLoad={follow} className="absolute inset-0 h-full w-full border-0 bg-white" />
          )}
        </div>
      </div>
    </div>
  );
}

import { Activity, ArrowLeft, BarChart3, FlaskConical, Layers, Loader2, ScrollText, Workflow } from "lucide-react";
import { useEffect, useMemo, useRef, useState } from "react";
import * as api from "@/api";
import { Body, Button, Page, PageEmpty, cn } from "@/design";
import { useLoad } from "@/hooks";
import { go, hrefOf } from "@/route";
import { getExperiment, resolveCatalogObject } from "./ai/api";

/** What an experiment has in MLflow, as a menu beside it (MLflow's own sidebar holds these and the console hides it): the parts that work here. */
const SECTIONS = [
  { key: "runs", label: "Runs", icon: BarChart3 },
  { key: "traces", label: "Traces", icon: Workflow },
  { key: "evaluation-runs", label: "Evaluation runs", icon: FlaskConical },
  { key: "models", label: "Models", icon: Layers },
  { key: "overview", label: "Overview", icon: Activity },
] as const;

/** Where in an experiment a place in MLflow is: `experiments/3/traces?x=1` is experiment 3, section traces. */
function experimentOf(place: string): { id: string; section: string } | null {
  const m = /^experiments\/([^/?]+)(?:\/([^/?]+))?/.exec(place);
  return m?.[1] ? { id: m[1], section: m[2] ?? "" } : null;
}

/** An experiment of the catalog, opened straight into MLflow's own screens (Runs first), as Databricks does. */
export function MlflowExperiment({ ws, id }: { ws: string; id: string }) {
  const found = useLoad(async () => {
    const { name } = await resolveCatalogObject(ws, id, "experiment");
    return (await getExperiment(ws, name)).experiment.experiment_id;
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
  return <MlflowView ws={ws} to={`experiments/${found.data}/runs`} />;
}

/** MLflow's own screens (traces, runs, comparison, versions) inside the console. The page is MLflow's, served by the Data server's door at
 * `/mlflow-ui/` to this person's cookie, so everything it shows has been through the same checks as our own pages. Where you are in it is kept in
 * this page's address, so the back button, a reload and a shared link come back to the same place. */
export function MlflowView({ ws, to }: { ws: string; to: string }) {
  const [state, setState] = useState<"opening" | "ready" | { error: string }>("opening");
  const [place, setPlace] = useState(to);
  const frame = useRef<HTMLIFrameElement>(null);
  // The frame is loaded once, where it was asked to be; after that MLflow moves itself and the address follows.
  const first = useMemo(() => to, [ws]); // eslint-disable-line react-hooks/exhaustive-deps
  useEffect(() => {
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
            {SECTIONS.map((s) => (
              <button
                key={s.key}
                type="button"
                onClick={() => goTo(`experiments/${inExperiment.id}/${s.key}`)}
                aria-current={inExperiment.section === s.key ? "page" : undefined}
                className={cn(
                  "flex h-8 cursor-pointer items-center gap-2 rounded-md px-2 text-left text-sm",
                  inExperiment.section === s.key ? "bg-accent/15 font-medium text-foreground" : "text-muted hover:bg-card-hover hover:text-foreground",
                )}
              >
                <s.icon className="size-4 shrink-0" aria-hidden /> {s.label}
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

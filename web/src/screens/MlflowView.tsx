import { Activity, ArrowLeft, Loader2 } from "lucide-react";
import { useEffect, useMemo, useRef, useState } from "react";
import * as api from "@/api";
import { Button, Page, PageEmpty } from "@/design";
import { hrefOf } from "@/route";

/** MLflow's own screens (traces, runs, comparison, versions) inside the console. The page is MLflow's, served by the Data server's door at
 * `/mlflow-ui/` to this person's cookie, so everything it shows has been through the same checks as our own pages. Where you are in it is kept in
 * this page's address, so the back button, a reload and a shared link come back to the same place. */
export function MlflowView({ ws, to }: { ws: string; to: string }) {
  const [state, setState] = useState<"opening" | "ready" | { error: string }>("opening");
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
      const place = inner.location.hash.replace(/^#\/?/, "");
      history.replaceState(history.state, "", hrefOf({ screen: "mlflow-view", ws, to: place }));
    };
    inner.addEventListener("hashchange", here);
    here();
  };

  if (typeof state === "object") {
    return (
      <Page title="MLflow">
        <PageEmpty icon={Activity} title="MLflow could not be opened">{state.error}</PageEmpty>
      </Page>
    );
  }
  return (
    <div className="flex h-full min-h-0 flex-col">
      <div className="flex h-9 shrink-0 items-center border-b border-border bg-card px-2">
        <Button variant="ghost" size="sm" onClick={() => history.back()}>
          <ArrowLeft /> Back
        </Button>
      </div>
      <div className="relative min-h-0 flex-1">
        {state === "opening" ? (
          <div className="flex h-full items-center justify-center gap-2 text-sm text-muted">
            <Loader2 className="animate-spin" aria-hidden /> Opening MLflow…
          </div>
        ) : (
          <iframe
            ref={frame}
            title="MLflow"
            src={`/mlflow-ui/#/${first}`}
            onLoad={follow}
            className="absolute inset-0 h-full w-full border-0 bg-white"
          />
        )}
      </div>
    </div>
  );
}

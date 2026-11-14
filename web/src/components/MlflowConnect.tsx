import { Copy } from "lucide-react";
import { Button, toast } from "@/design";

/** What to type to start sending ML work here: the workspace's tracking address and how to sign in with the standard client. */
export function MlflowConnect({ ws, hint }: { ws: string; hint: string }) {
  const snippet = `import mlflow
mlflow.set_tracking_uri("${location.origin}/api/v1/workspaces/${ws}/mlflow")   # token: MLFLOW_TRACKING_TOKEN
mlflow.set_experiment("catalog.schema.my_experiment")`;
  return (
    <div className="mx-auto flex max-w-xl flex-col items-center gap-3 py-4 text-center">
      <p className="text-sm text-muted">{hint}</p>
      <pre className="w-full overflow-x-auto rounded-md border border-border bg-background/50 p-3 text-left font-mono text-xs text-foreground">{snippet}</pre>
      <Button
        size="sm"
        onClick={() => {
          void navigator.clipboard.writeText(snippet).then(() => toast.success("Copied"));
        }}
      >
        <Copy /> Copy
      </Button>
    </div>
  );
}

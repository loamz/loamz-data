import { RefreshCw } from "lucide-react";
import * as api from "@/api";
import { Button } from "@/design";
import { useLoad } from "@/hooks";

/** The tail of the endpoint's saved stdout. It is what the runner has reported so far, not a live stream. */
export function Logs({ ws, id }: { ws: string; id: string }) {
  const logs = useLoad(async () => (await api.servingLogs(ws, id)).lines, `${ws}/${id}`);
  return (
    <div className="flex max-w-4xl flex-col gap-2">
      <div className="flex items-center justify-between gap-3">
        <p className="text-sm text-muted">The last lines the runner has reported. This is not a live stream: press Refresh to look again.</p>
        <Button variant="secondary" size="sm" onClick={logs.reload} disabled={logs.loading}>
          <RefreshCw /> Refresh
        </Button>
      </div>
      {logs.error ? (
        <p role="alert" className="text-sm text-danger">{logs.error.status === 404 ? "Only the owner of this endpoint can read its logs." : logs.error.message}</p>
      ) : logs.loading && !logs.data ? (
        <p className="text-sm text-muted">Loading…</p>
      ) : logs.data?.length ? (
        <pre className="scroll-area max-h-[60vh] overflow-auto rounded-md border border-border bg-background/50 p-3 font-mono text-xs">{logs.data.join("\n")}</pre>
      ) : (
        <p className="text-sm text-muted">Nothing reported yet.</p>
      )}
    </div>
  );
}

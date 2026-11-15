import { AlertCircle, Cpu, Loader2, Play, RefreshCw, Square, X } from "lucide-react";
import { useCallback, useEffect, useState } from "react";
import * as api from "@/api";
import { Button, cn, toast } from "@/design";

function formatSpan(ms: number): string {
  if (ms < 60_000) return `${Math.round(ms / 1000)}s`;
  const m = Math.floor(ms / 60_000);
  return `${m}m`;
}

export interface NotebookKernelBarProps {
  ws: string;
  activeCompute?: string;
  onSwitchCompute?: () => void;
  className?: string;
}

export function NotebookKernelBar({ ws, activeCompute, onSwitchCompute, className }: NotebookKernelBarProps) {
  const [kernels, setKernels] = useState<api.Kernel[] | null>(null);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const [actionInProgress, setActionInProgress] = useState<string | null>(null);

  const load = useCallback(() => {
    setLoading(true);
    setError(null);
    api.listKernels(ws)
      .then(
        (list) => {
          setKernels(list);
          setLoading(false);
        },
        (e: unknown) => {
          setError(e instanceof Error ? e.message : "Kernel service unavailable.");
          setLoading(false);
        },
      );
  }, [ws]);

  useEffect(() => {
    load();
    const timer = setInterval(load, 15_000);
    return () => clearInterval(timer);
  }, [load]);

  const active = kernels?.find((k) => (activeCompute ? k.compute === activeCompute : true) && k.state !== "stopped") ?? kernels?.[0];

  const handleStart = async () => {
    setActionInProgress("start");
    try {
      const targetCompute = activeCompute ?? "default";
      const started = await api.startKernel(ws, targetCompute);
      toast.success("Kernel started", `Compute: ${started.compute_name ?? started.compute}`);
      load();
    } catch (e) {
      toast.error("Could not start kernel", e instanceof Error ? e.message : "");
    } finally {
      setActionInProgress(null);
    }
  };

  const handleRestart = async () => {
    if (!active) return;
    setActionInProgress("restart");
    try {
      await api.restartKernel(ws, active.id);
      toast.success("Kernel restarted");
      load();
    } catch (e) {
      toast.error("Could not restart kernel", e instanceof Error ? e.message : "");
    } finally {
      setActionInProgress(null);
    }
  };

  const handleInterrupt = async () => {
    if (!active) return;
    setActionInProgress("interrupt");
    try {
      await api.interruptKernel(ws, active.id);
      toast.success("Kernel execution interrupted");
      load();
    } catch (e) {
      toast.error("Could not interrupt kernel", e instanceof Error ? e.message : "");
    } finally {
      setActionInProgress(null);
    }
  };

  const handleStop = async () => {
    if (!active) return;
    setActionInProgress("stop");
    try {
      await api.stopKernel(ws, active.id);
      toast.success("Kernel stopped");
      load();
    } catch (e) {
      toast.error("Could not stop kernel", e instanceof Error ? e.message : "");
    } finally {
      setActionInProgress(null);
    }
  };

  if (loading && !kernels) {
    return (
      <div className={cn("flex h-8 items-center gap-2 border-b border-border bg-card px-3 text-xs text-muted", className)} role="status" aria-label="Kernel status loading">
        <Loader2 className="size-3.5 animate-spin" aria-hidden />
        <span>Connecting to kernel…</span>
      </div>
    );
  }

  if (error && !kernels) {
    return (
      <div className={cn("flex h-8 items-center justify-between border-b border-border bg-card px-3 text-xs text-danger", className)} role="alert">
        <div className="flex items-center gap-1.5">
          <AlertCircle className="size-3.5" aria-hidden />
          <span>{error}</span>
        </div>
        <Button size="sm" variant="ghost" onClick={load}>Retry</Button>
      </div>
    );
  }

  const idleTime = active?.last_activity_ms ? Math.max(0, Date.now() - active.last_activity_ms) : 0;
  const isIdle = active?.state === "idle";
  const isBusy = active?.state === "busy";
  const isStarting = active?.state === "starting" || actionInProgress === "start";

  return (
    <div
      className={cn("flex h-8 shrink-0 flex-wrap items-center justify-between gap-2 border-b border-border bg-card px-3 text-xs", className)}
      role="region"
      aria-label="Kernel toolbar"
    >
      <div className="flex items-center gap-2.5">
        {active ? (
          <div className="flex items-center gap-1.5">
            <span
              className={cn(
                "size-2 rounded-full",
                isIdle && "bg-emerald-500",
                isBusy && "animate-pulse bg-amber-500",
                isStarting && "animate-spin rounded-sm bg-accent",
                active.state === "stopped" && "bg-muted",
              )}
              aria-hidden
            />
            <span className="font-medium text-foreground">
              Kernel: <span className="capitalize">{active.state}</span>
            </span>
            <span className="text-muted">·</span>
            <span className="inline-flex items-center gap-1 text-muted">
              <Cpu className="size-3" aria-hidden />
              <span>{active.compute_name ?? active.compute}</span>
            </span>
            {isIdle && idleTime > 30_000 && (
              <>
                <span className="text-muted">·</span>
                <span className="text-muted">idle {formatSpan(idleTime)}</span>
              </>
            )}
          </div>
        ) : (
          <div className="flex items-center gap-1.5 text-muted">
            <span className="size-2 rounded-full bg-muted" aria-hidden />
            <span>No kernel attached</span>
          </div>
        )}
      </div>

      <div className="flex items-center gap-1">
        {active && active.state !== "stopped" ? (
          <>
            <Button
              size="sm"
              variant="secondary"
              onClick={handleRestart}
              disabled={actionInProgress !== null}
              title="Restart kernel"
              aria-label="Restart kernel"
            >
              <RefreshCw className={cn("size-3", actionInProgress === "restart" && "animate-spin")} />
              <span>Restart</span>
            </Button>
            <Button
              size="sm"
              variant="secondary"
              onClick={handleInterrupt}
              disabled={!isBusy || actionInProgress !== null}
              title="Interrupt execution"
              aria-label="Interrupt kernel execution"
            >
              <Square className="size-3" />
              <span>Interrupt</span>
            </Button>
            {onSwitchCompute && (
              <Button size="sm" variant="ghost" onClick={onSwitchCompute} title="Switch compute">
                <Cpu className="size-3" />
                <span>Switch compute</span>
              </Button>
            )}
            <Button
              size="icon-sm"
              variant="ghost"
              onClick={handleStop}
              disabled={actionInProgress !== null}
              title="Stop kernel"
              aria-label="Stop kernel"
            >
              <X className="size-3" />
            </Button>
          </>
        ) : (
          <>
            <Button
              size="sm"
              variant="primary"
              onClick={handleStart}
              disabled={actionInProgress === "start"}
              title="Start Python kernel"
            >
              <Play className="size-3" />
              <span>Start kernel</span>
            </Button>
            {onSwitchCompute && (
              <Button size="sm" variant="ghost" onClick={onSwitchCompute} title="Switch compute">
                <Cpu className="size-3" />
                <span>Compute</span>
              </Button>
            )}
          </>
        )}
      </div>
    </div>
  );
}

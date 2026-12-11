import { useCallback, useEffect, useState } from "react";
import { Button, Dialog, DialogContent, DialogFooter, Select } from "@/design";
import * as api from "@/api";
import { computeState } from "@/computeState";
import { StateDot } from "@/components/StateDot";
import { useLoad } from "@/hooks";

const key = (ws: string) => `loamz.compute.${ws}`;

function remembered(ws: string): string {
  try {
    return localStorage.getItem(key(ws)) ?? "";
  } catch {
    return "";
  }
}

/** The compute a statement runs on in this workspace: the one the person chose (remembered here). There is no automatic choice:
 *  nothing runs until a compute is selected, and the one in use is always the one shown. With a single compute available it is
 *  selected for them, visibly. Shared by every screen that runs SQL. */
export function useCompute(ws: string) {
  const targets = useLoad(() => api.computeTargets(ws), ws);
  const [chosen, setChosen] = useState(() => remembered(ws));
  useEffect(() => setChosen(remembered(ws)), [ws]);
  useEffect(() => {
    const t = setInterval(targets.reload, 15_000);
    return () => clearInterval(t);
  }, [targets.reload]);
  const all = targets.data ?? [];
  const online = all.filter((c) => c.online);
  // A remembered choice that no longer exists is dropped, not silently replaced by another.
  const valid = all.some((c) => c.id === chosen);
  const only = all.length === 1 ? all[0]!.id : "";
  const target = valid ? chosen : only;
  const choose = useCallback(
    (id: string) => {
      setChosen(id);
      try {
        localStorage.setItem(key(ws), id);
      } catch {
        /* the choice then lasts until the page closes */
      }
    },
    [ws],
  );
  const current = all.find((c) => c.id === target);
  // What a person may run on is only what is running: a machine whose agent answers.
  const running = current ? computeState(current) === "running" : false;
  return { online, all, current, running, target: target || undefined, choose, reload: targets.reload, loaded: targets.data !== undefined };
}

/** What the compute in use is doing while a statement waits on it. */
export function useWaitingOn(compute: ReturnType<typeof useCompute>, running: boolean): string {
  const { current, reload } = compute;
  useEffect(() => {
    if (!running) return;
    const t = setInterval(reload, 2000);
    return () => clearInterval(t);
  }, [running, reload]);
  if (!current) return "the compute";
  return `Running on ${current.name}`;
}

export function ComputePicker({ compute, className = "w-52" }: { compute: ReturnType<typeof useCompute>; className?: string }) {
  const { all, target, choose } = compute;
  return (
    <Select
      size="sm"
      className={className}
      aria-label="Compute"
      placeholder="Select compute"
      value={target ?? ""}
      onValueChange={choose}
      options={all.map((c) => ({ value: c.id, label: `${c.name} · machine`, leading: <StateDot state={computeState(c)} /> }))}
    />
  );
}

/** Databricks' "Attach to an existing compute resource": pick one. */
export function AttachCompute({ compute, open, onOpenChange }: { compute: ReturnType<typeof useCompute>; open: boolean; onOpenChange: (o: boolean) => void }) {
  const [pick, setPick] = useState("");
  useEffect(() => {
    if (open) setPick(compute.target ?? compute.all[0]?.id ?? "");
  }, [open]); // eslint-disable-line react-hooks/exhaustive-deps
  const chosen = compute.all.find((c) => c.id === pick);
  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogContent title="Attach to an existing compute resource">
        <div className="mt-4 space-y-3">
          <Select
            aria-label="Compute"
            placeholder={compute.all.length === 0 ? "No compute yet" : "Select compute"}
            value={pick}
            onValueChange={setPick}
            options={compute.all.map((c) => ({ value: c.id, label: c.name, leading: <StateDot state={computeState(c)} /> }))}
          />
          <DialogFooter>
            <Button
              variant="primary"
              disabled={!chosen}
              onClick={() => {
                if (!chosen) return;
                compute.choose(chosen.id);
                onOpenChange(false);
              }}
            >
              Attach and Close
            </Button>
          </DialogFooter>
        </div>
      </DialogContent>
    </Dialog>
  );
}

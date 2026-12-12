import { useEffect, useState } from "react";
import { Button, Dialog, DialogContent, DialogFooter, Input, Select, toast } from "@/design";
import * as api from "@/api";
import { AgentCommand } from "@/components/AgentCommand";

const MEMORY = [1024, 2048, 4096, 8192, 16384].map((mb) => ({ value: String(mb), label: `${mb / 1024} GB` }));
const CPU = [
  { value: "500", label: "½ CPU" },
  { value: "1000", label: "1 CPU" },
  { value: "2000", label: "2 CPUs" },
  { value: "4000", label: "4 CPUs" },
];

/** Create compute: a machine of your own that connects out. Name it, size its runs, and start its agent with the secret shown once. */
export function CreateCompute({ ws, open, onOpenChange, onCreated }: { ws: string; open: boolean; onOpenChange: (o: boolean) => void; onCreated: () => void }) {
  const [name, setName] = useState("");
  const [memory, setMemory] = useState("2048");
  const [cpu, setCpu] = useState("1000");
  const [busy, setBusy] = useState(false);
  const [machine, setMachine] = useState<api.Compute | null>(null);

  useEffect(() => {
    if (!open) return;
    setName("");
    setMachine(null);
  }, [open]);

  if (machine?.secret) {
    return (
      <Dialog open={open} onOpenChange={(o) => { onOpenChange(o); if (!o) onCreated(); }}>
        <DialogContent title={`Start the agent on ${machine.name}`} description="This secret is shown once. Keep it in a file only the agent's user can read." className="max-w-xl">
          <AgentCommand secret={machine.secret} />
        </DialogContent>
      </Dialog>
    );
  }

  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogContent title="Create compute" description="A server you run connects out to this one and takes work in a sandbox. Nothing is opened on it.">
        <form
          className="mt-4 space-y-4"
          onSubmit={async (e) => {
            e.preventDefault();
            if (!name.trim()) return;
            setBusy(true);
            try {
              const made = await api.attachCompute(ws, { name: name.trim(), max_memory_mb: Number(memory), max_cpu_millis: Number(cpu) });
              if (made.secret) setMachine(made);
              else {
                toast.success(`Created ${made.name}`);
                onOpenChange(false);
                onCreated();
              }
            } catch (err) {
              toast.error("Could not create it", (err as Error).message);
            } finally {
              setBusy(false);
            }
          }}
        >
          <label className="block space-y-1.5">
            <span className="text-xs font-medium text-foreground">Name</span>
            <Input autoFocus value={name} onChange={(e) => setName(e.target.value)} placeholder="oracle" />
          </label>
          <div className="grid grid-cols-2 gap-3">
            <label className="block space-y-1.5">
              <span className="text-xs font-medium text-foreground">Memory per run</span>
              <Select aria-label="Memory per run" value={memory} onValueChange={setMemory} options={MEMORY} />
            </label>
            <label className="block space-y-1.5">
              <span className="text-xs font-medium text-foreground">CPU per run</span>
              <Select aria-label="CPU per run" value={cpu} onValueChange={setCpu} options={CPU} />
            </label>
          </div>
          <DialogFooter>
            <Button type="submit" variant="primary" disabled={busy || !name.trim()}>
              Create
            </Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  );
}

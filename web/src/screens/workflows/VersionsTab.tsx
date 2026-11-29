import { useState } from "react";
import { Principal } from "@/components/Principal";
import { Button, toast } from "@/design";
import { WorkflowGraph } from "@/components/workflows/WorkflowGraph";
import { when } from "@/format";
import { go } from "@/route";
import { startRun, type Version, type Workflow } from "@/workflows";
import { messageOf, ms } from "./use";

export function VersionsTab({ base, ws, w, items, names }: { base: string; ws: string; w: Workflow; items: Version[]; names: Record<string, string> }) {
  const [open, setOpen] = useState<number | null>(items[0]?.version ?? null);
  const shown = items.find((v) => v.version === open);
  if (!items.length) return <p className="text-sm text-muted">Nothing is published yet. Publish the draft on the Steps tab to make the first version.</p>;
  const run = async (v: Version) => {
    try {
      const made = await startRun(base, w.id, { params: {}, version: v.version });
      go({ screen: "workflows", ws, id: w.id, tab: "runs", run: made.run_id });
    } catch (e) {
      toast.error(messageOf(e));
    }
  };
  return (
    <div className="space-y-4">
      <table className="w-full text-left text-sm">
        <thead className="text-muted"><tr><th className="p-2 font-medium">Version</th><th className="p-2 font-medium">Published</th><th className="p-2 font-medium">By</th><th className="p-2 font-medium">Steps</th><th /></tr></thead>
        <tbody>
          {items.map((v) => (
            <tr key={v.version} className={`h-10 cursor-pointer border-t border-border hover:bg-card-hover ${open === v.version ? "bg-card-hover" : ""}`} onClick={() => setOpen(v.version)}>
              <td className="p-2 font-medium tabular-nums">v{v.version}{v.version === w.published_version ? <span className="ml-2 text-xs font-normal text-success">current</span> : null}</td>
              <td className="p-2 text-muted" title={new Date(ms(v.published_at)).toLocaleString()}>{when(ms(v.published_at))}</td>
              <td className="p-2"><Principal id={v.published_by} /></td>
              <td className="p-2 tabular-nums text-muted">{v.definition.steps.length}</td>
              <td className="p-2 text-right"><Button variant="ghost" size="sm" onClick={(e) => { e.stopPropagation(); void run(v); }}>Run this version</Button></td>
            </tr>
          ))}
        </tbody>
      </table>
      {shown && <WorkflowGraph steps={shown.definition.steps} agents={names} selected={null} onSelect={() => undefined} />}
    </div>
  );
}

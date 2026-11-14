import { ArrowLeft, Download, Folder, FileText } from "lucide-react";
import { useState } from "react";
import { Button, PageEmpty, toast } from "@/design";
import { mapArtifacts } from "./model";
import { downloadArtifact, listRunFiles } from "./api";
import { useLoad } from "@/hooks";

export function RunFiles({ ws, experimentId, runId }: { ws: string; experimentId: string; runId: string }) {
  const [folder, setFolder] = useState("");
  const root = `${experimentId}/${runId}/artifacts`;
  const path = folder ? `${root}/${folder}` : root;
  const listing = useLoad(() => listRunFiles(ws, path), `${ws}:${path}`);
  const files = mapArtifacts(listing.data);

  const download = async (name: string) => {
    try {
      const blob = await downloadArtifact(ws, `${root}/${name}`);
      const url = URL.createObjectURL(blob);
      const link = document.createElement("a");
      link.href = url;
      link.download = name.split("/").slice(-1)[0] ?? name;
      link.click();
      setTimeout(() => URL.revokeObjectURL(url), 1000);
    } catch (error) {
      toast.error("Could not download the file", error instanceof Error ? error.message : "The request failed.");
    }
  };

  if (listing.error) return <p role="alert" className="text-sm text-danger">{listing.error.message}</p>;
  if (listing.loading) return <p className="text-sm text-muted">Loading files…</p>;

  return (
    <section className="flex flex-col gap-2">
      <div className="flex items-center gap-2">
        <h3 className="text-sm font-semibold">Run files</h3>
        {folder && (
          <Button variant="ghost" size="sm" onClick={() => setFolder(folder.split("/").slice(0, -1).join("/"))}>
            <ArrowLeft /> Back
          </Button>
        )}
      </div>
      {files.length === 0 ? (
        <PageEmpty icon={FileText} title="No files yet">Files logged to this run will appear here.</PageEmpty>
      ) : (
        <ul className="divide-y divide-border rounded-lg border border-border">
          {files.map((file) => (
            <li key={`${file.directory ? "d" : "f"}:${file.path}`} className="flex min-h-control-lg items-center gap-2 px-3 py-1.5">
              {file.directory ? <Folder className="text-muted" aria-hidden /> : <FileText className="text-muted" aria-hidden />}
              {file.directory ? (
                <button type="button" className="min-w-0 flex-1 truncate text-left text-sm text-accent hover:underline" onClick={() => setFolder(file.path)}>
                  {file.path}/
                </button>
              ) : (
                <>
                  <span className="min-w-0 flex-1 truncate text-sm">{file.path}</span>
                  {file.size !== null && <span className="text-xs text-muted">{file.size.toLocaleString()} B</span>}
                  <Button variant="ghost" size="sm" aria-label={`Download ${file.path}`} onClick={() => void download(file.path)}>
                    <Download /> Download
                  </Button>
                </>
              )}
            </li>
          ))}
        </ul>
      )}
    </section>
  );
}

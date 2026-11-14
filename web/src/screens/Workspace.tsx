import {
  Calendar,
  ChevronRight,
  FileCode,
  Folder,
  Loader2,
  Play,
  Save,
} from "lucide-react";
import { useEffect, useState } from "react";
import * as api from "@/api";
import { kindIcon } from "@/kinds";
import { Button, Dialog, DialogContent, DialogFooter, Input, toast } from "@/design";
import { computeState } from "@/computeState";
import { ComputePicker, useCompute } from "@/components/ComputePicker";
import { WorkspaceEditor } from "@/components/WorkspaceEditor";
import { WorkspaceTree } from "@/components/WorkspaceTree";

/** Two-pane data engineering workspace: volume file tree on left, editor & run panel on right. */
export function Workspace({ ws }: { ws: string; me?: api.Me }) {
  const [selectedVolumeId, setSelectedVolumeId] = useState<string | undefined>();
  const [selectedPath, setSelectedPath] = useState<string | undefined>();

  const [editorContent, setEditorContent] = useState<string>("");
  const [savedContent, setSavedContent] = useState<string>("");
  const [isLoadingFile, setIsLoadingFile] = useState<boolean>(false);
  const [isSaving, setIsSaving] = useState<boolean>(false);

  // Compute selection for executing statements and jobs
  const compute = useCompute(ws);

  // Auto-select first online/running compute if none is selected
  useEffect(() => {
    if (!compute.target && compute.online.length > 0) {
      const first =
        compute.online.find((c) => computeState(c, Date.now()) === "running") ?? compute.online[0];
      if (first) compute.choose(first.id);
    }
  }, [compute.target, compute.online, compute.choose]);

  // Run outcome state
  const [currentRun, setCurrentRun] = useState<api.Run | null>(null);
  const [isRunning, setIsRunning] = useState<boolean>(false);
  const [runStartedAt, setRunStartedAt] = useState<number | null>(null);
  const [runError, setRunError] = useState<string | null>(null);

  // Schedule modal state
  const [scheduleOpen, setScheduleOpen] = useState<boolean>(false);
  const [scheduleName, setScheduleName] = useState<string>("");
  const [cronSchedule, setCronSchedule] = useState<string>("0 0 * * *");
  const [isScheduling, setIsScheduling] = useState<boolean>(false);

  const isDirty = Boolean(selectedPath) && editorContent !== savedContent;
  const isPy = Boolean(selectedPath?.toLowerCase().endsWith(".py"));
  const isSql = Boolean(selectedPath?.toLowerCase().endsWith(".sql"));
  const canRun = isPy || isSql;

  // Load file content when a file is selected from the tree
  const handleSelectFile = async (file: { volumeId: string; path: string; size?: number }) => {
    setSelectedVolumeId(file.volumeId);
    setSelectedPath(file.path);
    setIsLoadingFile(true);
    try {
      const blob = await api.download(ws, file.volumeId, file.path);
      const text = await blob.text();
      setEditorContent(text);
      setSavedContent(text);
      setCurrentRun(null);
      setRunError(null);
    } catch (err) {
      toast.error(`Could not open ${file.path}`, (err as Error).message);
      setEditorContent("");
      setSavedContent("");
    } finally {
      setIsLoadingFile(false);
    }
  };

  // Save active file content
  const handleSave = async (content = editorContent) => {
    if (!selectedVolumeId || !selectedPath) return;
    setIsSaving(true);
    try {
      const blob = new Blob([content], { type: "text/plain" });
      await api.upload(ws, selectedVolumeId, selectedPath, blob);
      setSavedContent(content);
      toast.success(`Saved ${selectedPath.split("/").pop() ?? selectedPath}`);
    } catch (err) {
      toast.error(`Could not save ${selectedPath}`, (err as Error).message);
    } finally {
      setIsSaving(false);
    }
  };

  // Execute the active file
  const handleRun = async () => {
    if (!selectedVolumeId || !selectedPath) return;
    if (!compute.target) {
      toast.error("No compute selected", "Please select an active compute resource first.");
      return;
    }

    // Save unsaved changes before running
    if (isDirty) {
      await handleSave(editorContent);
    }

    setIsRunning(true);
    setRunError(null);
    setRunStartedAt(Date.now());

    try {
      let runObj: api.Run;
      if (isPy) {
        const fileName = selectedPath.split("/").pop() ?? selectedPath;
        runObj = await api.submitJob(ws, {
          title: fileName,
          file: { volume: selectedVolumeId, path: selectedPath },
          inputs: [selectedVolumeId],
          reads: [selectedVolumeId],
          target: compute.target,
        });
      } else if (isSql) {
        runObj = await api.runStatement(ws, editorContent, 100, 30, compute.target);
      } else {
        toast.error("Unsupported file", "Only Python (.py) and SQL (.sql) files can be run.");
        setIsRunning(false);
        return;
      }

      setCurrentRun(runObj);
      if (!api.isRunning(runObj)) {
        setIsRunning(false);
      }
    } catch (err) {
      setRunError((err as Error).message);
      setIsRunning(false);
      toast.error("Run failed", (err as Error).message);
    }
  };

  // Live polling of run status until completion
  useEffect(() => {
    if (!currentRun || !api.isRunning(currentRun)) {
      if (isRunning) setIsRunning(false);
      return;
    }

    setIsRunning(true);
    const timer = setInterval(async () => {
      try {
        const updated = await api.run(ws, currentRun.id);
        setCurrentRun(updated);
        if (!api.isRunning(updated)) {
          setIsRunning(false);
        }
      } catch {
        // Keep polling on transient errors
      }
    }, 1200);

    return () => clearInterval(timer);
  }, [ws, currentRun?.id, currentRun?.state]);

  // Create schedule from active .py file
  const handleCreateSchedule = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!selectedVolumeId || !selectedPath) return;
    setIsScheduling(true);
    try {
      await api.createSchedule(ws, {
        name: scheduleName.trim(),
        cron: cronSchedule.trim(),
        job: {
          file: { volume: selectedVolumeId, path: selectedPath },
        },
      });
      toast.success(`Schedule "${scheduleName}" created`);
      setScheduleOpen(false);
    } catch (err) {
      toast.error("Could not schedule file", (err as Error).message);
    } finally {
      setIsScheduling(false);
    }
  };

  // Parse path for breadcrumb display
  const pathParts = selectedPath ? selectedPath.split("/") : [];
  const activeFileName = pathParts.pop() ?? "";
  const activeDirPath = pathParts.join("/");

  return (
    <div className="flex h-full w-full min-h-0 overflow-hidden bg-background">
      {/* Left pane: Volume file tree */}
      <div className="flex h-full min-h-0 w-64 shrink-0 flex-col border-r border-border bg-surface/30">
        <WorkspaceTree
          ws={ws}
          selectedVolumeId={selectedVolumeId}
          selectedPath={selectedPath}
          onSelectVolume={(v) => setSelectedVolumeId(v)}
          onSelectFile={handleSelectFile}
        />
      </div>

      {/* Right pane: Top toolbar + Editor */}
      <div className="flex h-full min-h-0 flex-1 flex-col overflow-hidden">
        {selectedPath ? (
          <>
            {/* Top Toolbar */}
            <div className="flex shrink-0 items-center justify-between border-b border-border bg-surface/50 px-4 py-2 text-xs gap-3">
              {/* Breadcrumb & dirty dot */}
              <div className="flex min-w-0 items-center gap-2">
                <Folder className="size-4 shrink-0 text-muted" aria-hidden />
                <span className="shrink-0 text-xs text-muted">Volume</span>
                {activeDirPath && (
                  <>
                    <ChevronRight className="size-3 shrink-0 text-muted/60" aria-hidden />
                    <span className="truncate text-xs text-muted">{activeDirPath}</span>
                  </>
                )}
                <ChevronRight className="size-3 shrink-0 text-muted/60" aria-hidden />
                <span className="truncate text-xs font-semibold text-foreground">{activeFileName}</span>
                {isDirty && (
                  <span
                    className="size-2 shrink-0 rounded-full bg-warning animate-pulse"
                    title="Unsaved changes"
                    aria-label="Unsaved changes"
                  />
                )}
              </div>

              {/* Action buttons */}
              <div className="flex shrink-0 items-center gap-2">
                <Button
                  variant="secondary"
                  size="sm"
                  onClick={() => void handleSave()}
                  disabled={!isDirty || isSaving || isLoadingFile}
                  title="Save changes (⌘S / Ctrl+S)"
                >
                  <Save className="size-3.5" /> Save
                </Button>

                <ComputePicker compute={compute} />

                <Button
                  variant="primary"
                  size="sm"
                  onClick={() => void handleRun()}
                  disabled={isRunning || isSaving || isLoadingFile || !canRun}
                  title={
                    !compute.target
                      ? "Select compute first"
                      : !compute.running
                        ? "Selected compute is not running"
                        : !canRun
                          ? "Only .py and .sql files can be run"
                          : "Run file"
                  }
                >
                  {isRunning ? (
                    <>
                      <Loader2 className="size-3.5 animate-spin" /> Running…
                    </>
                  ) : (
                    <>
                      <Play className="size-3.5 fill-current" /> Run file
                    </>
                  )}
                </Button>

                <Button
                  variant="secondary"
                  size="sm"
                  onClick={() => {
                    setScheduleName(`${activeFileName.replace(/\.[^.]+$/, "")}-schedule`);
                    setCronSchedule("0 0 * * *");
                    setScheduleOpen(true);
                  }}
                  disabled={!isPy || isSaving || isLoadingFile}
                  title={!isPy ? "Only Python files can be scheduled" : "Schedule file"}
                >
                  <Calendar className="size-3.5" /> Schedule
                </Button>
              </div>
            </div>

            {/* Editor Area */}
            <WorkspaceEditor
              ws={ws}
              path={selectedPath}
              value={editorContent}
              savedValue={savedContent}
              onChange={setEditorContent}
              onSave={handleSave}
              readOnly={isLoadingFile}
              run={currentRun}
              isRunning={isRunning}
              runStartedAt={runStartedAt}
              runError={runError}
            />
          </>
        ) : (
          <div className="flex h-full min-h-0 flex-1 items-center justify-center bg-background/50 p-8">
            <div className="text-center">
              <FileCode className="mx-auto size-10 text-muted" aria-hidden />
              <h3 className="mt-3 text-sm font-semibold text-foreground">No file open</h3>
              <p className="mt-1 max-w-sm text-xs text-muted">
                Select a file from the workspace tree on the left to view, edit, run, or schedule it.
              </p>
            </div>
          </div>
        )}
      </div>

      {/* Schedule Dialog */}
      <Dialog open={scheduleOpen} onOpenChange={setScheduleOpen}>
        <DialogContent
          title="Schedule file"
          description={`Schedule ${activeFileName} to run on a recurring schedule.`}
        >
          <form className="mt-4 space-y-4" onSubmit={handleCreateSchedule}>
            <label className="block space-y-1.5">
              <span className="text-xs font-medium text-foreground">Schedule name</span>
              <Input
                value={scheduleName}
                onChange={(e) => setScheduleName(e.target.value)}
                placeholder="daily-orders-batch"
                required
              />
            </label>

            <label className="block space-y-1.5">
              <span className="text-xs font-medium text-foreground">Cadence (Cron expression)</span>
              <Input
                value={cronSchedule}
                onChange={(e) => setCronSchedule(e.target.value)}
                placeholder="0 0 * * *"
                required
              />
              <span className="block text-2xs text-muted">
                Standard 5-part cron syntax in UTC. Examples: <code>0 0 * * *</code> (daily at midnight),{" "}
                <code>0 * * * *</code> (every hour).
              </span>
            </label>

            <DialogFooter>
              <Button type="button" variant="secondary" onClick={() => setScheduleOpen(false)}>
                Cancel
              </Button>
              <Button
                type="submit"
                variant="primary"
                disabled={isScheduling || !scheduleName.trim() || !cronSchedule.trim()}
              >
                {isScheduling ? "Creating…" : "Create schedule"}
              </Button>
            </DialogFooter>
          </form>
        </DialogContent>
      </Dialog>
    </div>
  );
}

/** Re-exported Named component used by Catalog.tsx */
export function Named({ kind, name }: { kind: api.Kind; name: string }) {
  const Icon = kindIcon[kind];
  return (
    <span className="inline-flex min-w-0 items-center gap-2">
      <Icon className="shrink-0 text-muted" aria-hidden />
      <span className="truncate font-medium text-accent">{name}</span>
    </span>
  );
}

export default Workspace;

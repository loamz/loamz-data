import {
  ChevronDown,
  ChevronUp,
  Clock,
  ExternalLink,
  FileCode,
  FileText,
  Terminal,
} from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { defaultKeymap, history, historyKeymap, indentWithTab } from "@codemirror/commands";
import { python } from "@codemirror/lang-python";
import { PostgreSQL, sql } from "@codemirror/lang-sql";
import { HighlightStyle, bracketMatching, indentOnInput, syntaxHighlighting } from "@codemirror/language";
import { Compartment, EditorState } from "@codemirror/state";
import { EditorView, drawSelection, highlightActiveLine, keymap, lineNumbers, placeholder } from "@codemirror/view";
import { tags as t } from "@lezer/highlight";

import type * as api from "@/api";
import { elapsedText, useClock } from "@/clock";
import { Badge, Button, Tabs, TabsList, TabsTrigger, cn } from "@/design";
import { ResultGrid } from "@/components/ResultGrid";
import { StateBadge, span } from "@/components/RunBits";
import { go } from "@/route";

/** Neutral theme matching the design system tokens in light and dark mode. */
const look = EditorView.theme({
  "&": { color: "var(--foreground)", backgroundColor: "transparent", fontSize: "13px", height: "100%" },
  "&.cm-focused": { outline: "none" },
  ".cm-scroller": { fontFamily: "var(--font-geist-mono)", lineHeight: "1.6", overflow: "auto" },
  ".cm-content": { caretColor: "var(--accent)", padding: "8px 0" },
  ".cm-cursor": { borderLeftColor: "var(--accent)" },
  ".cm-gutters": { backgroundColor: "transparent", color: "var(--muted-foreground)", border: "none" },
  ".cm-activeLine": { backgroundColor: "color-mix(in srgb, var(--accent) 6%, transparent)" },
  ".cm-activeLineGutter": { backgroundColor: "transparent", color: "var(--foreground)" },
  ".cm-selectionBackground, &.cm-focused > .cm-scroller > .cm-selectionLayer .cm-selectionBackground": {
    backgroundColor: "color-mix(in srgb, var(--accent) 25%, transparent)",
  },
  ".cm-placeholder": { color: "var(--muted-foreground)" },
  ".cm-tooltip": {
    backgroundColor: "var(--card)",
    color: "var(--foreground)",
    border: "1px solid var(--border)",
    borderRadius: "8px",
    boxShadow: "var(--shadow-md)",
  },
  ".cm-matchingBracket": { backgroundColor: "color-mix(in srgb, var(--accent) 22%, transparent)" },
});

const colours = HighlightStyle.define([
  { tag: [t.keyword, t.operatorKeyword, t.modifier], color: "var(--accent)", fontWeight: "600" },
  { tag: [t.string, t.special(t.string)], color: "var(--success)" },
  { tag: [t.number, t.bool, t.null], color: "var(--warning)" },
  { tag: [t.lineComment, t.blockComment], color: "var(--muted-foreground)", fontStyle: "italic" },
  { tag: [t.typeName, t.className, t.definition(t.variableName), t.function(t.variableName)], color: "var(--foreground)" },
  { tag: t.operator, color: "var(--muted)" },
]);

function getLanguageExtension(path?: string | null) {
  if (!path) return [];
  const lower = path.toLowerCase();
  if (lower.endsWith(".py")) {
    return [python()];
  }
  if (lower.endsWith(".sql")) {
    return [sql({ dialect: PostgreSQL, upperCaseKeywords: true })];
  }
  return [];
}

export interface WorkspaceEditorProps {
  ws?: string;
  path?: string | null;
  value: string;
  savedValue?: string;
  onChange: (value: string) => void;
  onSave?: (value: string) => void;
  readOnly?: boolean;
  run?: api.Run | null;
  isRunning?: boolean;
  runStartedAt?: number | null;
  runError?: string | null;
  className?: string;
}

export function WorkspaceEditor({
  ws,
  path,
  value,
  savedValue,
  onChange,
  onSave,
  readOnly = false,
  run,
  isRunning = false,
  runStartedAt,
  runError,
  className,
}: WorkspaceEditorProps) {
  const host = useRef<HTMLDivElement>(null);
  const view = useRef<EditorView | null>(null);
  const readOnlyCompartment = useRef(new Compartment());
  const latest = useRef({ onChange, onSave, value });
  latest.current = { onChange, onSave, value };

  const [panelTab, setPanelTab] = useState<"output" | "logs" | "files">("output");
  const [panelOpen, setPanelOpen] = useState(true);

  const isDirty = savedValue !== undefined && value !== savedValue;

  const clock = useClock(isRunning);

  // Auto-open panel on new run
  useEffect(() => {
    if (run || isRunning || runError) {
      setPanelOpen(true);
      setPanelTab("output");
    }
  }, [run?.id, isRunning, runError]);

  // Determine file language label
  const languageLabel = path?.toLowerCase().endsWith(".py")
    ? "Python"
    : path?.toLowerCase().endsWith(".sql")
      ? "SQL"
      : "Plain text";

  // Initialize CodeMirror instance
  useEffect(() => {
    if (!host.current) return;

    const langExt = getLanguageExtension(path);

    const saveKeyHandler = () => {
      const v = view.current;
      const text = v ? v.state.doc.toString() : latest.current.value;
      latest.current.onSave?.(text);
      return true;
    };

    const state = EditorState.create({
      doc: value,
      extensions: [
        lineNumbers(),
        history(),
        drawSelection(),
        highlightActiveLine(),
        indentOnInput(),
        bracketMatching(),
        syntaxHighlighting(colours),
        ...langExt,
        placeholder(readOnly ? "Loading file…" : "Type code or text here…"),
        readOnlyCompartment.current.of([
          EditorState.readOnly.of(readOnly),
          EditorView.editable.of(!readOnly),
        ]),
        keymap.of([
          { key: "Mod-s", run: saveKeyHandler },
          indentWithTab,
          ...defaultKeymap,
          ...historyKeymap,
        ]),
        EditorView.updateListener.of((u) => {
          if (u.docChanged) {
            latest.current.onChange(u.state.doc.toString());
          }
        }),
        look,
      ],
    });

    const v = new EditorView({ state, parent: host.current });
    view.current = v;

    return () => {
      v.destroy();
      view.current = null;
    };
    // Recreate when file path changes to adapt syntax highlighting
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [path]);

  // Keep CodeMirror content in sync with value prop
  useEffect(() => {
    const v = view.current;
    if (v && v.state.doc.toString() !== value) {
      v.dispatch({
        changes: { from: 0, to: v.state.doc.length, insert: value },
      });
    }
  }, [value]);

  // Dynamically toggle read-only mode
  useEffect(() => {
    const v = view.current;
    if (v) {
      v.dispatch({
        effects: readOnlyCompartment.current.reconfigure([
          EditorState.readOnly.of(readOnly),
          EditorView.editable.of(!readOnly),
        ]),
      });
    }
  }, [readOnly]);

  const hasOutputFiles =
    run?.kind === "job" &&
    run.state === "succeeded" &&
    Boolean(run.spec?.output);

  const showPanel = Boolean(run || isRunning || runError);

  return (
    <div
      className={cn("flex h-full min-h-0 flex-1 flex-col overflow-hidden bg-background", className)}
      onKeyDown={(e) => {
        if ((e.ctrlKey || e.metaKey) && e.key === "s") {
          e.preventDefault();
          onSave?.(value);
        }
      }}
    >
      {/* Editor area */}
      <div className="relative min-h-0 flex-1 overflow-hidden">
        <div ref={host} className="h-full w-full" />
      </div>

      {/* Editor footer status bar */}
      <div className="flex shrink-0 items-center justify-between border-t border-border bg-surface/60 px-3 py-1 text-2xs text-muted">
        <div className="flex items-center gap-3">
          <span>{languageLabel}</span>
          {isDirty && (
            <span className="inline-flex items-center gap-1.5 text-warning font-medium">
              <span className="size-1.5 rounded-full bg-warning" aria-hidden /> Unsaved changes
            </span>
          )}
          {readOnly && <span className="italic">Read only</span>}
        </div>
        <div className="flex items-center gap-2">
          <span>Press ⌘S / Ctrl+S to save</span>
        </div>
      </div>

      {/* Run Output Panel */}
      {showPanel && (
        <div className="flex shrink-0 flex-col border-t border-border bg-card">
          {/* Panel Header */}
          <div className="flex items-center gap-2 border-b border-border/80 px-3 py-1.5 text-xs">
            <button
              type="button"
              className="inline-flex items-center gap-1.5 text-xs font-semibold text-foreground hover:text-accent cursor-pointer"
              onClick={() => setPanelOpen((open) => !open)}
              aria-label={panelOpen ? "Collapse output panel" : "Expand output panel"}
            >
              {panelOpen ? <ChevronDown className="size-3.5 text-muted" /> : <ChevronUp className="size-3.5 text-muted" />}
              <span>Run Output</span>
            </button>

            {run ? (
              <StateBadge state={run.state} />
            ) : isRunning ? (
              <Badge tone="accent">running</Badge>
            ) : runError ? (
              <Badge tone="danger">failed</Badge>
            ) : null}

            {/* Elapsed Time */}
            {run && run.run_ms >= 0 ? (
              <span className="inline-flex items-center gap-1 text-2xs text-muted tabular-nums">
                <Clock className="size-3 text-muted" /> {span(run.run_ms)}
              </span>
            ) : isRunning && runStartedAt ? (
              <span className="inline-flex items-center gap-1 text-2xs text-muted tabular-nums">
                <Clock className="size-3 text-muted animate-spin" /> {elapsedText(clock - runStartedAt)}
              </span>
            ) : null}

            {/* Tabs (when expanded) */}
            {panelOpen && (
              <Tabs
                value={panelTab}
                onValueChange={(v) => setPanelTab(v as "output" | "logs" | "files")}
                className="ml-2"
              >
                <TabsList variant="line" className="h-7">
                  <TabsTrigger value="output" className="text-2xs py-1 px-2.5">
                    Output
                  </TabsTrigger>
                  <TabsTrigger value="logs" className="text-2xs py-1 px-2.5">
                    Logs
                  </TabsTrigger>
                  {hasOutputFiles && (
                    <TabsTrigger value="files" className="text-2xs py-1 px-2.5">
                      Output files
                    </TabsTrigger>
                  )}
                </TabsList>
              </Tabs>
            )}

            <span className="flex-1" />

            {/* Link: Open run page */}
            {run?.id && (
              <a
                href={`/runs/${encodeURIComponent(run.id)}`}
                onClick={(e) => {
                  if (e.metaKey || e.ctrlKey || e.shiftKey || e.button !== 0) return;
                  e.preventDefault();
                  go({ screen: "run", ws: ws ?? "", id: run.id });
                }}
                className="inline-flex items-center gap-1 text-2xs font-medium text-accent hover:underline"
              >
                Open run page <ExternalLink className="size-3" />
              </a>
            )}
          </div>

          {/* Panel Body */}
          {panelOpen && (
            <div className="h-64 min-h-32 overflow-hidden bg-background/50">
              {panelTab === "output" && (
                <div className="h-full overflow-auto">
                  {runError ? (
                    <div className="p-3">
                      <p className="text-xs font-medium text-danger">Execution failed</p>
                      <pre className="mt-1 whitespace-pre-wrap font-mono text-2xs text-danger">{runError}</pre>
                    </div>
                  ) : run?.error ? (
                    <div className="p-3">
                      <p className="text-xs font-medium text-danger">{run.state === "timed_out" ? "Timed out" : "Run failed"}</p>
                      <pre className="mt-1 whitespace-pre-wrap font-mono text-2xs text-danger">{run.error}</pre>
                    </div>
                  ) : run?.result ? (
                    <ResultGrid result={run.result} elapsed={run.run_ms >= 0 ? span(run.run_ms) : undefined} />
                  ) : run?.stdout ? (
                    <pre className="scroll-area h-full p-3 font-mono text-2xs whitespace-pre-wrap break-words text-foreground">
                      {run.stdout}
                    </pre>
                  ) : isRunning ? (
                    <div className="flex h-full items-center justify-center text-xs text-muted">
                      <span className="inline-flex items-center gap-2">
                        <Terminal className="size-4 animate-pulse text-accent" /> Running…
                      </span>
                    </div>
                  ) : run?.state === "succeeded" ? (
                    <p className="p-4 text-xs text-muted">Run completed successfully with no rows or stdout returned.</p>
                  ) : (
                    <p className="p-4 text-xs text-muted">Run a file to see output results here.</p>
                  )}
                </div>
              )}

              {panelTab === "logs" && (
                <div className="h-full overflow-auto p-3">
                  {run?.stderr ? (
                    <pre className="whitespace-pre-wrap font-mono text-2xs text-danger">
                      {run.stderr}
                    </pre>
                  ) : run?.error ? (
                    <pre className="whitespace-pre-wrap font-mono text-2xs text-danger">
                      {run.error}
                    </pre>
                  ) : (
                    <p className="text-xs text-muted">No error logs recorded.</p>
                  )}
                </div>
              )}

              {panelTab === "files" && hasOutputFiles && (
                <div className="h-full overflow-auto p-4 space-y-2">
                  <div className="flex items-center gap-2 text-xs font-medium text-foreground">
                    <FileText className="size-4 text-accent" />
                    <span>Run output files</span>
                  </div>
                  <p className="text-xs text-muted">
                    Files produced by this job are stored in output volume{" "}
                    <span className="font-mono text-accent">{run.spec?.output}</span> under{" "}
                    <span className="font-mono text-foreground">runs/{run.id}/</span>.
                  </p>
                  {ws && run.spec?.output && (
                    <Button
                      variant="secondary"
                      size="sm"
                      onClick={() => go({ screen: "catalog", ws, id: run.spec?.output ?? null })}
                    >
                      View volume in Catalog
                    </Button>
                  )}
                </div>
              )}
            </div>
          )}
        </div>
      )}
    </div>
  );
}

export default WorkspaceEditor;

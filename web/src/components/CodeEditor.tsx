import { Suspense, lazy, type ComponentProps } from "react";

// CodeMirror is a third of the first visit's download and only the screens that edit code need it, so it arrives with them.
const View = lazy(() => import("./CodeEditorView").then((m) => ({ default: m.CodeEditor })));

export type { CodeEditorHandle } from "./CodeEditorView";

export function CodeEditor(props: ComponentProps<typeof View>) {
  return (
    <Suspense fallback={<div className="h-full min-h-0 w-full" />}>
      <View {...props} />
    </Suspense>
  );
}

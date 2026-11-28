// The part of Superset's extension API this extension uses (the host provides `@apache-superset/core` at run time).
declare module "@apache-superset/core" {
  interface Disposable {
    dispose(): void;
  }
  export const commands: {
    registerCommand(command: { id: string; title: string; icon?: string; description?: string }, callback: () => unknown): Disposable;
  };
  export const menus: {
    registerMenuItem(item: { view: string; command: string }, location: string, group: "primary" | "secondary" | "context"): Disposable;
  };
}

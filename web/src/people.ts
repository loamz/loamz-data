import { useEffect, useState } from "react";
import * as api from "./api";
import { site } from "./site";

/** Names of people and services, asked of the server in batches and kept for the session. An id that is not answered stays an id. */
const known = new Map<string, api.Shown | null>();
const waiting = new Set<string>();
const listeners = new Set<() => void>();
let scheduled = false;

function flush() {
  scheduled = false;
  if (site.kind !== "workspace") return;
  const ids = [...waiting].slice(0, 100);
  ids.forEach((i) => waiting.delete(i));
  if (!ids.length) return;
  api.people(site.ws, ids).then(
    (found) => {
      ids.forEach((i) => known.set(i, found.find((p) => p.principal === i) ?? null));
      listeners.forEach((l) => l());
    },
    () => ids.forEach((i) => known.set(i, null)),
  );
  if (waiting.size) schedule();
}

function schedule() {
  if (scheduled) return;
  scheduled = true;
  setTimeout(flush, 20);
}

/** How to show this person or service: its name and email once the server has said, else null. */
export function usePerson(principal: string): api.Shown | null {
  const [, tick] = useState(0);
  useEffect(() => {
    const on = () => tick((t) => t + 1);
    listeners.add(on);
    return () => void listeners.delete(on);
  }, []);
  const wanted = (principal.startsWith("user:") || principal.startsWith("sp:")) && site.kind === "workspace";
  if (wanted && !known.has(principal) && !waiting.has(principal)) {
    waiting.add(principal);
    schedule();
  }
  return known.get(principal) ?? null;
}

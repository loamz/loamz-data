import { useCallback, useEffect, useRef, useState } from "react";
import { AgentsError } from "@/agents";

export type Load<T> = { data?: T; error?: unknown; loading: boolean; reload: () => void };

/** Loads from Loamz Agents when `key` changes; with `every` set it asks again on that interval (a run being watched). The latest answer wins. */
export function useData<T>(load: () => Promise<T>, key: string, every?: number | false): Load<T> {
  const [state, setState] = useState<{ data?: T; error?: unknown; loading: boolean }>({ loading: true });
  const [tick, setTick] = useState(0);
  const latest = useRef(0);
  const fn = useRef(load);
  fn.current = load;
  useEffect(() => {
    const mine = ++latest.current;
    const ask = () =>
      fn.current().then(
        (data) => mine === latest.current && setState({ data, loading: false }),
        (error: unknown) => mine === latest.current && setState((s) => ({ ...s, error, loading: false })),
      );
    setState((s) => ({ ...(s.data !== undefined ? { data: s.data } : {}), loading: true }));
    void ask();
    if (!every) return;
    const timer = setInterval(() => void ask(), every);
    return () => clearInterval(timer);
  }, [key, tick, every]);
  const reload = useCallback(() => setTick((t) => t + 1), []);
  return { ...state, reload };
}

export const messageOf = (error: unknown): string => (error instanceof AgentsError || error instanceof Error ? error.message : "Something went wrong.");

/** Epoch seconds (what Loamz Agents sends) as milliseconds. */
export const ms = (seconds: number) => Math.round(seconds * 1000);

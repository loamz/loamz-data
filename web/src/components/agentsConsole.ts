// The Agents console in a frame, from the host's side: who is signed in, and one place in both addresses. loamz-data and loamz-chat each have
// this same file; what the two sides say to each other is described in loamz-agents, docs/guides/embedding.md.

import { useEffect, useLayoutEffect, useRef, useState, type RefObject } from "react";

/** How long the console may take to open before the host says that it did not. */
const OPENING_MS = 15_000;

/** For whom the console opens, and how it looks. The frame is told again whenever this is a new value. */
export interface ConsoleSignIn {
  token: string;
  /** The host's own id of the workspace, when the host chooses it. */
  workspace?: string;
  dark: boolean;
  /** The host's colours by name, when they differ from the console's own. */
  tokens?: Record<string, string>;
}

type FromConsole = { loamz: "agents-ready" } | { loamz: "agents-place"; place: string } | { loamz: "agents-sign-out" };
type ToConsole = ({ loamz: "agents-token" } & ConsoleSignIn) | { loamz: "agents-go"; place: string };

export interface AgentsConsole {
  frame: RefObject<HTMLIFrameElement | null>;
  /** Where the frame opens. It never changes afterwards, because a new address would load the whole app again. */
  src: string;
  state: "opening" | "open" | "failed";
}

/** Frames the console at `place`, an address within it such as `/agents?id=…`, and keeps the two in step from then on. */
export function useAgentsConsole(host: {
  origin: string;
  place: string;
  signIn: ConsoleSignIn | null;
  /** The person moved inside the frame. The move is in the browser's history already, so the host replaces its own address. */
  onPlace: (place: string) => void;
  onSignOut: () => void;
}): AgentsConsole {
  const { origin, place, signIn } = host;
  const frame = useRef<HTMLIFrameElement>(null);
  const [src] = useState(() => origin + (isPlace(place) ? place : "/"));
  /** How often the console said it is there: again after it was reloaded, and then it needs the sign-in again. */
  const [timesReady, setTimesReady] = useState(0);
  const [late, setLate] = useState(false);
  /** Where the frame is, or was last told to go. */
  const framePlace = useRef(place);

  const latest = useRef(host);
  latest.current = host;

  useLayoutEffect(() => {
    const hear = (event: MessageEvent) => {
      const message = readMessage(event, origin, frame.current?.contentWindow ?? null);
      switch (message?.loamz) {
        case "agents-ready":
          setTimesReady((times) => times + 1);
          break;
        case "agents-place":
          framePlace.current = message.place;
          latest.current.onPlace(message.place);
          break;
        case "agents-sign-out":
          latest.current.onSignOut();
          break;
      }
    };
    window.addEventListener("message", hear);
    return () => window.removeEventListener("message", hear);
  }, [origin]);

  const isOpen = timesReady > 0;
  useEffect(() => {
    if (isOpen) return;
    const timer = setTimeout(() => setLate(true), OPENING_MS);
    return () => clearTimeout(timer);
  }, [isOpen]);

  // In this order: the console goes nowhere before it knows its host.
  useLayoutEffect(() => {
    if (isOpen && signIn) tell(frame.current, { loamz: "agents-token", ...signIn }, origin);
  }, [origin, isOpen, timesReady, signIn]);

  const isSignedIn = isOpen && signIn !== null;
  useLayoutEffect(() => {
    if (!isSignedIn || place === framePlace.current || !isPlace(place)) return;
    framePlace.current = place;
    tell(frame.current, { loamz: "agents-go", place }, origin);
  }, [origin, isSignedIn, place]);

  return { frame, src, state: isOpen ? "open" : late ? "failed" : "opening" };
}

function tell(frame: HTMLIFrameElement | null, message: ToConsole, origin: string): void {
  frame?.contentWindow?.postMessage(message, origin);
}

/** What the console said, or null when it was said by anyone else. */
export function readMessage(event: Pick<MessageEvent<unknown>, "origin" | "source" | "data">, origin: string, frame: Window | null): FromConsole | null {
  if (!frame || event.source !== frame || event.origin !== origin) return null;
  const message = event.data as Partial<Record<string, unknown>> | null;
  switch (message?.loamz) {
    case "agents-ready":
    case "agents-sign-out":
      return { loamz: message.loamz };
    case "agents-place":
      return isPlace(message.place) ? { loamz: "agents-place", place: message.place } : null;
    default:
      return null;
  }
}

/** An address within the console, and not one of another site (`//example.com`). */
export function isPlace(value: unknown): value is string {
  return typeof value === "string" && /^\/(?![/\\])/.test(value);
}

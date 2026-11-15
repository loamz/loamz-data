// Who is signed in. People sign in through Keycloak (authorization code flow with PKCE; the public client `loamz-data`).
// The page keeps the session in sessionStorage, so it ends with the tab, and renews the access token with the refresh
// token shortly before it expires. There is no other way to sign in.

import { centralOrigin, relayTarget, site } from "./site";

const SESSION = "loamz-data-session";
const FLOW = "loamz-data-oidc";
const authority = import.meta.env.VITE_OIDC_AUTHORITY as string | undefined;
const clientId = (import.meta.env.VITE_OIDC_CLIENT_ID as string | undefined) ?? "loamz-data";

interface Session {
  access: string;
  refresh?: string;
  /** When the access token stops working, in milliseconds. */
  expires: number;
  /** For signing out of Keycloak too. */
  id?: string;
}

type Listener = () => void;
const listeners = new Set<Listener>();
export function onAuthChange(fn: Listener): () => void {
  listeners.add(fn);
  return () => listeners.delete(fn);
}
const changed = () => listeners.forEach((l) => l());

function read(): Session | null {
  try {
    return JSON.parse(sessionStorage.getItem(SESSION) ?? "null") as Session | null;
  } catch {
    return null;
  }
}

function write(s: Session | null): void {
  try {
    if (s) sessionStorage.setItem(SESSION, JSON.stringify(s));
    else sessionStorage.removeItem(SESSION);
  } catch {
    /* storage blocked: the session lasts until the page closes */
  }
  memory = s;
  changed();
}

let memory: Session | null = read();

/** Whether there is a session that can still be used or renewed. */
export function signedIn(): boolean {
  const s = memory ?? read();
  return Boolean(s && (s.expires > Date.now() || s.refresh));
}

/** The expiry of a JWT in milliseconds, or 0 if it cannot be read. */
export function expiryOf(token: string): number {
  try {
    const part = token.split(".")[1] ?? "";
    const json = atob(part.replace(/-/g, "+").replace(/_/g, "/").padEnd(Math.ceil(part.length / 4) * 4, "="));
    const exp = (JSON.parse(json) as { exp?: unknown }).exp;
    return typeof exp === "number" ? exp * 1000 : 0;
  } catch {
    return 0;
  }
}

let renewing: Promise<string | null> | null = null;

/** A token that is good for at least the next half minute, renewed if need be; null when the person must sign in again. */
export async function token(): Promise<string | null> {
  const s = memory ?? read();
  if (!s) return null;
  if (s.expires - 30_000 > Date.now()) return s.access;
  if (!s.refresh) {
    write(null);
    return null;
  }
  renewing ??= renew(s).finally(() => (renewing = null));
  return renewing;
}

async function renew(s: Session): Promise<string | null> {
  try {
    const r = await exchange({ grant_type: "refresh_token", refresh_token: s.refresh ?? "" });
    if (!r.ok) throw new Error("refused");
    return keep((await r.json()) as TokenAnswer, s.id);
  } catch {
    write(null);
    return null;
  }
}

/** Asks our own server to talk to Keycloak's token endpoint for us. Keycloak only lets exact addresses call it from a page, and every
 * workspace is a site of its own, so the page does not call it directly (see the server's `/api/v1/auth/token`). */
function exchange(body: Record<string, string>): Promise<Response> {
  return fetch("/api/v1/auth/token", { method: "POST", headers: { "Content-Type": "application/json" }, body: JSON.stringify(body) });
}

interface TokenAnswer {
  access_token: string;
  refresh_token?: string;
  id_token?: string;
  expires_in?: number;
}

function keep(a: TokenAnswer, previousId?: string): string {
  const expires = a.expires_in ? Date.now() + a.expires_in * 1000 : expiryOf(a.access_token);
  write({ access: a.access_token, refresh: a.refresh_token, expires, id: a.id_token ?? previousId });
  return a.access_token;
}

export const hasOidc = Boolean(authority);

function random(bytes = 32): string {
  const a = crypto.getRandomValues(new Uint8Array(bytes));
  return btoa(String.fromCharCode(...a)).replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/, "");
}

async function challenge(verifier: string): Promise<string> {
  const d = await crypto.subtle.digest("SHA-256", new TextEncoder().encode(verifier));
  return btoa(String.fromCharCode(...new Uint8Array(d))).replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/, "");
}

let discovered: { authorization_endpoint: string; end_session_endpoint?: string } | null = null;
async function endpoints() {
  if (discovered) return discovered;
  const r = await fetch(`${authority}/.well-known/openid-configuration`);
  if (!r.ok) throw new Error("The sign-in service did not answer.");
  discovered = await r.json();
  return discovered!;
}

let starting: Promise<void> | null = null;

/** Sends the browser to Keycloak, and brings it back to where it was. A workspace site comes back through the account site's relay,
 * because Keycloak only accepts exact addresses and a workspace has an address of its own. */
export function startLogin(): Promise<void> {
  starting ??= begin().catch((e: unknown) => {
    starting = null;
    throw e;
  });
  return starting;
}

async function begin(): Promise<void> {
  if (!authority) throw new Error("Sign-in is not set up for this address (VITE_OIDC_AUTHORITY).");
  const verifier = random();
  const workspace = site.kind === "workspace";
  const redirect = workspace ? `${centralOrigin}/relay` : `${location.origin}/`;
  const state = workspace ? `${random(16)}.${btoa(location.origin).replace(/\+/g, "-").replace(/\//g, "_")}` : random(16);
  saveFlow({ verifier, state, redirect, back: location.pathname + location.search });
  const { authorization_endpoint } = await endpoints();
  const q = new URLSearchParams({
    client_id: clientId,
    response_type: "code",
    // `organization:*` asks for every organization the person belongs to, not just one.
    scope: "openid organization:*",
    redirect_uri: redirect,
    state,
    code_challenge: await challenge(verifier),
    code_challenge_method: "S256",
  });
  location.assign(`${authorization_endpoint}?${q}`);
}

/** The two addresses on the account site that are not screens. `/relay` hands a sign-in code on to the workspace site that asked for it,
 * and `/signout` ends the session here and in Keycloak (a workspace site sends you there, so signing out is the same everywhere).
 * Returns whether this page was one of them. */
export function relayIfNeeded(): boolean {
  if (site.kind !== "account") return false;
  if (location.pathname === "/signout") {
    void signOut();
    return true;
  }
  if (location.pathname !== "/relay") return false;
  const target = relayTarget(new URLSearchParams(location.search).get("state") ?? "", location.protocol, site.base);
  location.replace(target ? `${target}/${location.search}` : "/");
  return true;
}

interface Flow {
  verifier: string;
  state: string;
  redirect: string;
  back: string;
}
const FLOW_LIFE_MS = 10 * 60 * 1000;

/** What a sign-in in progress needs when Keycloak sends the person back. Kept by its `state`, in storage every tab of this site shares, so a
 * second tab, a second click or a reload cannot replace it, and the return is matched to the sign-in that asked for it. */
function saveFlow(f: Flow): void {
  try {
    const now = Date.now();
    for (let i = localStorage.length - 1; i >= 0; i--) {
      const k = localStorage.key(i);
      if (k?.startsWith(FLOW + ":")) {
        const at = Number(JSON.parse(localStorage.getItem(k) ?? "{}").at ?? 0);
        if (now - at > FLOW_LIFE_MS) localStorage.removeItem(k);
      }
    }
    localStorage.setItem(`${FLOW}:${f.state}`, JSON.stringify({ ...f, at: now }));
  } catch {
    /* storage blocked: the sign-in cannot be matched, and says so when it returns */
  }
}

function takeFlow(state: string): Flow | null {
  try {
    const key = `${FLOW}:${state}`;
    const raw = localStorage.getItem(key);
    localStorage.removeItem(key);
    if (!state || !raw) return null;
    const f = JSON.parse(raw) as Flow & { at: number };
    return Date.now() - f.at <= FLOW_LIFE_MS ? f : null;
  } catch {
    return null;
  }
}

let finishing: Promise<boolean> | null = null;

/** Back from Keycloak with `?code=…`: trades it for a session. Returns false if this page load was not a sign-in return. The code
 * can be used once, so this runs once however many times it is asked for (React runs effects twice while developing). */
export function finishLogin(): Promise<boolean> {
  finishing ??= complete();
  return finishing;
}

async function complete(): Promise<boolean> {
  const p = new URLSearchParams(location.search);
  if (p.get("error") && authority) {
    history.replaceState(null, "", location.pathname);
    throw new Error(p.get("error_description") || "The sign-in was not completed.");
  }
  const code = p.get("code");
  if (!code || !authority) return false;
  const saved = takeFlow(p.get("state") ?? "");
  if (!saved) {
    history.replaceState(null, "", "/");
    throw new Error("This sign-in has expired or was already used. Try again.");
  }
  const r = await exchange({ grant_type: "authorization_code", code, redirect_uri: saved.redirect, code_verifier: saved.verifier });
  history.replaceState(null, "", saved.back && saved.back !== "/" ? saved.back : "/");
  if (!r.ok) throw new Error("The sign-in service refused the code.");
  keep((await r.json()) as TokenAnswer);
  return true;
}

let leaving = false;
/** True from the moment someone chose to sign out, so a workspace site does not start signing them in again. */
export const leavingNow = () => leaving;

/** Ends the session here and in Keycloak, and goes to the account site's front page. */
export async function signOut(): Promise<void> {
  leaving = true;
  const s = memory ?? read();
  write(null);
  if (site.kind === "workspace") {
    // MLflow's screens keep their own cookie for 12 hours: end it here, before this browser is handed to anyone else.
    if (s?.access) {
      for (const tool of ["mlflow-ui", "airflow-ui", "superset-ui"]) {
        await fetch(`/api/v1/workspaces/${site.ws}/${tool}/session`, { method: "DELETE", headers: { Authorization: `Bearer ${s.access}` } }).catch(() => undefined);
      }
    }
    // Only the account site can end the whole session: it holds its own, and it is the address Keycloak sends people back to.
    location.assign(`${centralOrigin}/signout`);
    return;
  }
  try {
    const { end_session_endpoint } = await endpoints();
    if (end_session_endpoint) {
      // Without `id_token_hint` Keycloak cannot tell a real request from a forged one and asks "Do you want to log out?" on a page with no
      // way back. A session that has lost its ID token gets a new one from its refresh token first.
      let hint = s?.id;
      if (!hint && s?.refresh) {
        try {
          const r = await exchange({ grant_type: "refresh_token", refresh_token: s.refresh });
          if (r.ok) hint = ((await r.json()) as TokenAnswer).id_token;
        } catch {
          /* no hint: Keycloak asks, and still signs out */
        }
      }
      const q = new URLSearchParams({ client_id: clientId, post_logout_redirect_uri: centralOrigin + "/" });
      if (hint) q.set("id_token_hint", hint);
      location.assign(`${end_session_endpoint}?${q}`);
    }
  } catch {
    /* Keycloak did not answer: signed out here at least */
  }
}

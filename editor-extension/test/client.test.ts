import { describe, expect, it, vi } from "vitest";
import { ApiError, AuthError, LoamzClient, buildRequest, problemMessage } from "../src/client";

const cfg = { baseUrl: "http://127.0.0.1:8020", workspace: "w 1/2" };

const answer = (status: number, body: unknown) => new Response(typeof body === "string" ? body : JSON.stringify(body), { status });

function client(fetchImpl: typeof fetch, token: string | undefined = "tok") {
  return new LoamzClient(cfg, { readToken: () => token, fetch: fetchImpl, timeoutMs: 200 });
}

describe("buildRequest", () => {
  it("puts the workspace in the path, escaped, and the token in the header", () => {
    const r = buildRequest(cfg, "abc", "GET", "/compute/targets");
    expect(r.url).toBe("http://127.0.0.1:8020/api/v1/workspaces/w%201%2F2/compute/targets");
    expect(r.init.headers.Authorization).toBe("Bearer abc");
    expect(r.init.body).toBeUndefined();
  });

  it("sends a JSON body with its type, and drops empty query values", () => {
    const r = buildRequest(cfg, "abc", "POST", "/sql/statements", { sql: "select 1", limit: 5 }, { kind: "sql", state: undefined, limit: 20, q: "" });
    expect(r.url).toBe("http://127.0.0.1:8020/api/v1/workspaces/w%201%2F2/sql/statements?kind=sql&limit=20");
    expect(r.init.headers["Content-Type"]).toBe("application/json");
    expect(JSON.parse(r.init.body ?? "")).toEqual({ sql: "select 1", limit: 5 });
  });
});

describe("problemMessage", () => {
  it("takes the server's own sentence", () => {
    expect(problemMessage(409, JSON.stringify({ detail: "this-machine is stopped. Start it first.", status: 409 }))).toBe("this-machine is stopped. Start it first.");
  });
  it("says something plain when the answer is not a problem document", () => {
    expect(problemMessage(502, "<html>bad gateway</html>")).toBe("Something went wrong on the server.");
    expect(problemMessage(404, "")).toBe("The request failed (404).");
  });
});

describe("LoamzClient", () => {
  it("maps compute targets and sends the target and wait with a statement", async () => {
    const f = vi.fn(async (url: string | URL | Request, init?: RequestInit) => {
      void init;
      return String(url).endsWith("/compute/targets") ? answer(200, { items: [{ id: "c1", name: "this-machine", kind: "agent", online: true }] }) : answer(200, { id: "r1", state: "succeeded" });
    });
    const c = client(f as unknown as typeof fetch);
    expect((await c.computeTargets())[0]?.name).toBe("this-machine");
    await c.runStatement("select 1", { limit: 100, target: "c1", waitS: 20 });
    const [, init] = f.mock.calls[1] ?? [];
    expect(JSON.parse(String(init?.body))).toEqual({ sql: "select 1", limit: 100, wait_s: 20, target: "c1" });
  });

  it("reads the token again for every request", async () => {
    let n = 0;
    const seen: string[] = [];
    const f = vi.fn(async (_u: string | URL | Request, init?: RequestInit) => {
      seen.push(String((init?.headers as Record<string, string>).Authorization));
      return answer(200, { items: [] });
    });
    const c = new LoamzClient(cfg, { readToken: () => `t${++n}`, fetch: f as unknown as typeof fetch });
    await c.computeTargets();
    await c.computeTargets();
    expect(seen).toEqual(["Bearer t1", "Bearer t2"]);
  });

  it("says plainly when there is no token, without calling the server", async () => {
    const f = vi.fn();
    await expect(client(f as unknown as typeof fetch, "  ").computeTargets()).rejects.toBeInstanceOf(AuthError);
    expect(f).not.toHaveBeenCalled();
  });

  it("treats a 401 as an expired token, and never puts the token in the message", async () => {
    const c = client((async () => answer(401, { detail: "bad token SECRET-TOKEN" })) as unknown as typeof fetch, "SECRET-TOKEN");
    const err = await c.computeTargets().catch((e: unknown) => e);
    expect(err).toBeInstanceOf(AuthError);
    expect(String((err as Error).message)).not.toContain("SECRET-TOKEN");
  });

  it("carries the server's sentence and status on other errors", async () => {
    const c = client((async () => answer(409, { detail: "this-machine is stopped. Start it first." })) as unknown as typeof fetch);
    const err = (await c.runStatement("select 1", { limit: 1 }).catch((e: unknown) => e)) as ApiError;
    expect(err.status).toBe(409);
    expect(err.message).toBe("this-machine is stopped. Start it first.");
  });

  it("gives up when the server does not answer in time", async () => {
    const slow = ((_u: string, init?: RequestInit) => new Promise((_res, rej) => init?.signal?.addEventListener("abort", () => rej(Object.assign(new Error("x"), { name: "AbortError" }))))) as unknown as typeof fetch;
    const err = (await client(slow).computeTargets().catch((e: unknown) => e)) as ApiError;
    expect(err.message).toBe("The server did not answer in time.");
  });

  it("reads table columns whose type is an object", async () => {
    const c = client((async () => answer(200, { columns: [{ name: "a", type: "long" }, { name: "b", type: { type: "list" } }] })) as unknown as typeof fetch);
    expect(await c.tableColumns("t1")).toEqual([
      { name: "a", type: "long" },
      { name: "b", type: '{"type":"list"}' },
    ]);
  });

  it("searches with the right route", async () => {
    const f = vi.fn(async (u: string | URL | Request) => {
      void u;
      return answer(200, { items: [{ id: "x", kind: "table", name: "trips", path: "nyc.main.trips", parent_id: "p" }] });
    });
    const hits = await client(f as unknown as typeof fetch).search("trip", "table");
    expect(hits[0]?.path).toBe("nyc.main.trips");
    expect(String(f.mock.calls[0]?.[0])).toContain("/search?q=trip&kind=table");
  });
});

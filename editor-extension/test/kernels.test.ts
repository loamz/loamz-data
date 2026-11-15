import { describe, expect, it, vi } from "vitest";
import { LoamzClient } from "../src/client";
import { kernelStatus, type Kernel } from "../src/model";

const cfg = { baseUrl: "http://127.0.0.1:8020", workspace: "w-data" };
const answer = (status: number, body: unknown) =>
  new Response(status === 204 || body === null ? null : typeof body === "string" ? body : JSON.stringify(body), { status });

function client(fetchImpl: typeof fetch, token = "tok") {
  return new LoamzClient(cfg, { readToken: () => token, fetch: fetchImpl, timeoutMs: 200 });
}

describe("Kernel Client API", () => {
  it("lists kernels and makes typed GET call", async () => {
    const f = vi.fn(async (url: string | URL | Request) => {
      expect(String(url)).toBe("http://127.0.0.1:8020/api/v1/workspaces/w-data/kernels");
      return answer(200, {
        items: [
          {
            id: "k-1",
            compute: "c-1",
            compute_name: "prod-machine",
            state: "idle",
            last_activity_ms: Date.now() - 30_000,
          },
        ],
      });
    });

    const c = client(f as unknown as typeof fetch);
    const list = await c.kernels();
    expect(list).toHaveLength(1);
    expect(list[0]?.id).toBe("k-1");
    expect(list[0]?.compute_name).toBe("prod-machine");
    expect(list[0]?.state).toBe("idle");
  });

  it("starts a kernel on compute with optional environment", async () => {
    const f = vi.fn(async (url: string | URL | Request, init?: RequestInit) => {
      expect(String(url)).toBe("http://127.0.0.1:8020/api/v1/workspaces/w-data/kernels");
      expect(init?.method).toBe("POST");
      expect(JSON.parse(String(init?.body))).toEqual({ compute: "c-1", environment: "uv-data" });
      return answer(201, {
        id: "k-new",
        compute: "c-1",
        compute_name: "prod-machine",
        state: "starting",
      });
    });

    const c = client(f as unknown as typeof fetch);
    const k = await c.startKernel({ compute: "c-1", environment: "uv-data" });
    expect(k.id).toBe("k-new");
    expect(k.state).toBe("starting");
  });

  it("handles getKernel, restart, interrupt, and delete lifecycle", async () => {
    const calls: { method?: string; url?: string }[] = [];
    const f = vi.fn(async (url: string | URL | Request, init?: RequestInit) => {
      calls.push({ method: init?.method, url: String(url) });
      if (init?.method === "GET") return answer(200, { id: "k-1", state: "idle" });
      if (init?.method === "POST" && String(url).endsWith("/restart"))
        return answer(200, { id: "k-1", state: "idle" });
      if (init?.method === "POST" && String(url).endsWith("/interrupt"))
        return answer(200, {});
      if (init?.method === "DELETE")
        return answer(204, "");
      return answer(200, {});
    });

    const c = client(f as unknown as typeof fetch);
    const k = await c.getKernel("k-1");
    expect(k.id).toBe("k-1");

    const restarted = await c.restartKernel("k-1");
    expect(restarted.state).toBe("idle");

    await c.interruptKernel("k-1");
    await c.deleteKernel("k-1");

    expect(calls).toEqual([
      { method: "GET", url: "http://127.0.0.1:8020/api/v1/workspaces/w-data/kernels/k-1" },
      { method: "POST", url: "http://127.0.0.1:8020/api/v1/workspaces/w-data/kernels/k-1/restart" },
      { method: "POST", url: "http://127.0.0.1:8020/api/v1/workspaces/w-data/kernels/k-1/interrupt" },
      { method: "DELETE", url: "http://127.0.0.1:8020/api/v1/workspaces/w-data/kernels/k-1" },
    ]);
  });

  it("builds gateway URL and websocket channels URL with token", () => {
    const c = client(vi.fn() as unknown as typeof fetch);
    expect(c.kernelGatewayUrl()).toBe("http://127.0.0.1:8020/api/v1/workspaces/w-data/kernels");
    expect(c.kernelChannelsWsUrl("k-abc", "my-token")).toBe(
      "ws://127.0.0.1:8020/api/v1/workspaces/w-data/kernels/k-abc/channels?token=my-token",
    );

    const secureClient = new LoamzClient(
      { baseUrl: "https://data.loamz.com", workspace: "w-secure" },
      { readToken: () => "tok" },
    );
    expect(secureClient.kernelChannelsWsUrl("k-xyz", "secret-tok")).toBe(
      "wss://data.loamz.com/api/v1/workspaces/w-secure/kernels/k-xyz/channels?token=secret-tok",
    );
  });
});

describe("kernelStatus formatting", () => {
  it("formats status when no kernel is running", () => {
    const status = kernelStatus(undefined, "warehouse-1");
    expect(status.text).toBe("$(notebook) Kernel: none");
    expect(status.tooltip).toContain("warehouse-1");
  });

  it("formats status for starting, busy, idle, and stopped states", () => {
    const now = 100_000;
    const base: Kernel = {
      id: "k-123",
      compute: "c-1",
      compute_name: "prod-box",
      state: "starting",
      created_at_ms: now - 5000,
      last_activity_ms: now - 5000,
    };

    expect(kernelStatus(base, undefined, now).text).toBe("$(sync~spin) Kernel: starting (prod-box)");

    base.state = "busy";
    expect(kernelStatus(base, undefined, now).text).toBe("$(loading~spin) Kernel: busy (prod-box)");

    base.state = "idle";
    base.last_activity_ms = now - 65_000;
    const idleStatus = kernelStatus(base, undefined, now);
    expect(idleStatus.text).toBe("$(notebook) Kernel: idle (prod-box)");
    expect(idleStatus.tooltip).toContain("idle 1 min 5 s");
    expect(idleStatus.tooltip).toContain("Click for quick actions");

    base.state = "stopped";
    expect(kernelStatus(base, undefined, now).text).toBe("$(debug-stop) Kernel: stopped (prod-box)");
  });
});

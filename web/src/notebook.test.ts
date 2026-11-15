import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import * as api from "./api";
import { mockResetKernels, standardNotebookTemplate } from "./mocks/kernels";

vi.mock("./auth", () => ({
  signOut: async () => undefined,
  token: async () => "mock-token",
}));

describe("Notebooks and Kernels API", () => {
  beforeEach(() => {
    mockResetKernels();
    vi.stubGlobal("window", { __LOAMZ_MOCK__: true });
  });

  afterEach(() => {
    vi.unstubAllGlobals();
  });

  it("lists kernels via mock layer", async () => {
    const kernels = await api.listKernels("preview");
    expect(kernels.length).toBeGreaterThanOrEqual(2);
    expect(kernels.some((k) => k.state === "idle")).toBe(true);
    expect(kernels.some((k) => k.compute_name === "prod-warehouse")).toBe(true);
  });

  it("starts, restarts, interrupts, and stops a kernel", async () => {
    const started = await api.startKernel("preview", "target-c", "uv-analytics", "analytics-warehouse");
    expect(started.id).toBeDefined();
    expect(started.compute).toBe("target-c");
    expect(started.compute_name).toBe("analytics-warehouse");
    expect(started.state).toBe("idle");

    const restarted = await api.restartKernel("preview", started.id);
    expect(restarted.state).toBe("idle");

    await api.interruptKernel("preview", started.id);
    await api.stopKernel("preview", started.id);

    const afterStop = await api.getKernel("preview", started.id);
    expect(afterStop.state).toBe("stopped");
  });

  it("calls real HTTP endpoints when mock is disabled", async () => {
    vi.stubGlobal("window", { __LOAMZ_MOCK__: false });

    const fetchMock = vi.fn().mockImplementation(async (url: string | URL | Request, init?: RequestInit) => {
      const u = String(url);
      if (u.endsWith("/kernels") && init?.method === "GET") {
        return new Response(JSON.stringify({ items: [{ id: "k-http", state: "idle", compute: "c-http" }] }), { status: 200 });
      }
      if (u.endsWith("/kernels") && init?.method === "POST") {
        return new Response(JSON.stringify({ id: "k-started", state: "starting", compute: "c-http" }), { status: 201 });
      }
      if (u.endsWith("/restart")) {
        return new Response(JSON.stringify({ id: "k-restarted", state: "idle" }), { status: 200 });
      }
      if (u.endsWith("/interrupt")) {
        return new Response("", { status: 200 });
      }
      if (init?.method === "DELETE") {
        return new Response(null, { status: 204 });
      }
      return new Response("{}", { status: 200 });
    });
    vi.stubGlobal("fetch", fetchMock);

    const list = await api.listKernels("ws-real");
    expect(list[0]?.id).toBe("k-http");

    const started = await api.startKernel("ws-real", "c-http");
    expect(started.id).toBe("k-started");

    const restarted = await api.restartKernel("ws-real", "k-started");
    expect(restarted.id).toBe("k-restarted");

    await api.interruptKernel("ws-real", "k-started");
    await api.stopKernel("ws-real", "k-started");
  });

  it("generates a valid standard .ipynb v4 notebook template", () => {
    const raw = standardNotebookTemplate("customer_segmentation.ipynb");
    const nb = JSON.parse(raw);
    expect(nb.nbformat).toBe(4);
    expect(nb.nbformat_minor).toBe(5);
    expect(nb.cells).toHaveLength(2);
    expect(nb.cells[0].cell_type).toBe("markdown");
    expect(nb.cells[0].source[0]).toContain("# customer_segmentation");
    expect(nb.cells[1].cell_type).toBe("code");
    expect(nb.cells[1].source.join("")).toContain("import loamz");
    expect(nb.metadata.language_info.name).toBe("python");
    expect(nb.metadata.kernelspec.name).toBe("python3");
  });
});

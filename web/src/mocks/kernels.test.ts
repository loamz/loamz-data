import { beforeEach, describe, expect, it } from "vitest";
import {
  mockGetKernel,
  mockInterruptKernel,
  mockListKernels,
  mockResetKernels,
  mockRestartKernel,
  mockStartKernel,
  mockStopKernel,
  standardNotebookTemplate,
} from "./kernels";

describe("mock kernels layer", () => {
  beforeEach(() => {
    mockResetKernels();
  });

  it("lists initial kernels and supports filtering", () => {
    const all = mockListKernels();
    expect(all.length).toBeGreaterThanOrEqual(2);
    expect(all.some((k) => k.state === "idle")).toBe(true);
    expect(all.some((k) => k.state === "busy")).toBe(true);

    const preview = mockListKernels("preview");
    expect(preview.length).toBe(all.length);
  });

  it("starts a new kernel on compute", () => {
    const k = mockStartKernel("w-test", "compute-cpu", "uv-env", "cpu-worker");
    expect(k.compute).toBe("compute-cpu");
    expect(k.compute_name).toBe("cpu-worker");
    expect(k.environment).toBe("uv-env");
    expect(k.state).toBe("idle");

    const found = mockGetKernel(k.id);
    expect(found.id).toBe(k.id);
  });

  it("handles stop, interrupt, and restart transitions", () => {
    const k = mockStartKernel("w-test", "compute-1");
    mockStopKernel(k.id);
    expect(mockGetKernel(k.id).state).toBe("stopped");

    const busyKernel = mockListKernels().find((x) => x.state === "busy");
    expect(busyKernel).toBeDefined();
    mockInterruptKernel(busyKernel!.id);
    expect(mockGetKernel(busyKernel!.id).state).toBe("idle");

    const restarted = mockRestartKernel(k.id);
    expect(restarted.state).toBe("idle");
  });

  it("generates valid standard initial notebook template (.ipynb v4)", () => {
    const raw = standardNotebookTemplate("revenue_analysis.ipynb");
    const parsed = JSON.parse(raw);
    expect(parsed.nbformat).toBe(4);
    expect(parsed.cells).toHaveLength(2);
    expect(parsed.cells[0].cell_type).toBe("markdown");
    expect(parsed.cells[0].source.join("")).toContain("# revenue_analysis");
    expect(parsed.cells[1].cell_type).toBe("code");
    expect(parsed.cells[1].source.join("")).toContain("import loamz");
    expect(parsed.metadata.kernelspec.name).toBe("python3");
  });
});

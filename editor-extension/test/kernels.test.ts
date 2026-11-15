import { describe, expect, it } from "vitest";
import { formatIdleTime, kernelStatusText, type Kernel } from "../src/model";
import { buildRequest } from "../src/client";

describe("kernel helpers", () => {
  it("formats idle time correctly", () => {
    expect(formatIdleTime(0)).toBe("0s");
    expect(formatIdleTime(45)).toBe("45s");
    expect(formatIdleTime(60)).toBe("1m");
    expect(formatIdleTime(240)).toBe("4m");
    expect(formatIdleTime(3600)).toBe("1h 0m");
    expect(formatIdleTime(3665)).toBe("1h 1m");
  });

  it("renders starting kernel status", () => {
    const k: Kernel = {
      id: "k-1",
      name: "Python 3",
      state: "starting",
      created_ms: Date.now(),
      last_active_ms: Date.now(),
    };
    const s = kernelStatusText(k, Date.now());
    expect(s.text).toContain("starting");
    expect(s.text).toContain("sync~spin");
  });

  it("renders running kernel status", () => {
    const k: Kernel = {
      id: "k-2",
      name: "PySpark",
      state: "running",
      compute: "modal-1",
      created_ms: Date.now() - 60000,
      last_active_ms: Date.now(),
    };
    const s = kernelStatusText(k, Date.now());
    expect(s.text).toContain("PySpark (busy)");
    expect(s.tooltip).toContain("executing");
  });

  it("renders idle kernel status with elapsed idle time", () => {
    const now = 1700000000000;
    const k: Kernel = {
      id: "k-3",
      name: "Python 3",
      state: "idle",
      created_ms: now - 3600000,
      last_active_ms: now - 300000, // 5 minutes ago
    };
    const s = kernelStatusText(k, now);
    expect(s.text).toBe("$(clock) Kernel: Python 3 (5m idle)");
    expect(s.tooltip).toContain("Auto-stops after 30m idle");
  });

  it("renders dead kernel status", () => {
    const k: Kernel = {
      id: "k-4",
      name: "Python 3",
      state: "dead",
      created_ms: Date.now() - 3600000,
      last_active_ms: Date.now() - 1800000,
    };
    const s = kernelStatusText(k, Date.now());
    expect(s.text).toContain("dead");
  });

  it("builds requests for kernel endpoints", () => {
    const cfg = { baseUrl: "https://data.example.com", workspace: "ws-123" };
    const getReq = buildRequest(cfg, "token-abc", "GET", "/kernels");
    expect(getReq.url).toBe("https://data.example.com/api/v1/workspaces/ws-123/kernels");

    const postReq = buildRequest(cfg, "token-abc", "POST", "/kernels", { compute: "vm-1" });
    expect(postReq.url).toBe("https://data.example.com/api/v1/workspaces/ws-123/kernels");
    expect(postReq.init.method).toBe("POST");
    expect(postReq.init.body).toBe(JSON.stringify({ compute: "vm-1" }));

    const delReq = buildRequest(cfg, "token-abc", "DELETE", "/kernels/k-1");
    expect(delReq.url).toBe("https://data.example.com/api/v1/workspaces/ws-123/kernels/k-1");
    expect(delReq.init.method).toBe("DELETE");
  });
});

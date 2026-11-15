import { describe, expect, it } from "vitest";
import * as mockConnections from "./connections";

describe("connections mock layer", () => {
  const ws = "ws-test-123";

  it("identifies fallback conditions", () => {
    expect(mockConnections.shouldFallback({ status: 404 })).toBe(true);
    expect(mockConnections.shouldFallback({ status: 501 })).toBe(true);
    expect(mockConnections.shouldFallback(new Error("Route /connections not found"))).toBe(true);
    expect(mockConnections.shouldFallback(new Error("NetworkError when attempting to fetch resource."))).toBe(true);
    expect(mockConnections.shouldFallback({ status: 400, message: "Invalid request" })).toBe(false);
  });

  it("lists initial seeded connections", async () => {
    const list = await mockConnections.getConnections(ws);
    expect(list.length).toBeGreaterThanOrEqual(4);
    const pg = list.find((c) => c.kind === "postgres");
    expect(pg).toBeDefined();
    expect(pg?.name).toBe("prod_pg");
    expect(pg?.host).toBe("db-prod.internal.loamz.net");
    expect(pg?.port).toBe(5432);
    expect(pg?.used_by?.length).toBeGreaterThan(0);
  });

  it("creates a connection with write-only secret and allowed hosts", async () => {
    const newConn = await mockConnections.createConnection(ws, {
      name: "test_mysql",
      kind: "mysql",
      host: "mysql.test.internal",
      port: 3306,
      database: "testdb",
      username: "reader",
      secret: "super_secret_pw",
      allowed_hosts: ["mysql.test.internal"],
    });

    expect(newConn.name).toBe("test_mysql");
    expect(newConn.kind).toBe("mysql");
    expect(newConn.secret).toBe("loamz-data/conn#test_mysql");
    expect(newConn.status).toBe("ok");

    const all = await mockConnections.getConnections(ws);
    expect(all.some((c) => c.name === "test_mysql")).toBe(true);
  });

  it("tests a connection and returns 20-row preview and sample tables", async () => {
    const res = await mockConnections.testConnection(ws, "prod_pg", { table: "orders" });
    expect(res.ok).toBe(true);
    expect(res.latency_ms).toBeGreaterThan(0);
    expect(res.tables).toContain("orders");
    expect(res.columns).toBeDefined();
    expect(res.rows).toBeDefined();
    expect(res.rows?.length).toBe(20);
    expect(res.rows?.[0]?.[0]).toBe("row-1");
  });

  it("deletes a connection", async () => {
    await mockConnections.deleteConnection(ws, "test_mysql");
    const all = await mockConnections.getConnections(ws);
    expect(all.some((c) => c.name === "test_mysql")).toBe(false);
  });

  it("submits ingest job and returns valid run", async () => {
    const run = await mockConnections.submitIngest(ws, {
      connection: "prod_pg",
      source: { tables: ["orders"] },
      target: "main.default.orders",
      mode: "replace",
    });

    expect(run.kind).toBe("job");
    expect(run.state).toBe("succeeded");
    expect(run.title).toContain("prod_pg.orders → main.default.orders");
    const stdout = JSON.parse(run.stdout || "{}");
    expect(stdout.rows).toBe(1420);
    expect(stdout.target).toBe("main.default.orders");
  });

  it("manages kernels", async () => {
    const kernels = await mockConnections.getKernels(ws);
    expect(kernels.length).toBeGreaterThanOrEqual(1);

    const started = await mockConnections.startKernel(ws, { compute: "vm-test", name: "Python 3 Test" });
    expect(started.id).toBeDefined();
    expect(started.name).toBe("Python 3 Test");
    expect(started.compute).toBe("vm-test");
    expect(started.state).toBe("idle");

    await mockConnections.deleteKernel(ws, started.id);
    const remaining = await mockConnections.getKernels(ws);
    expect(remaining.some((k) => k.id === started.id)).toBe(false);
  });
});

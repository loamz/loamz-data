import { describe, expect, it } from "vitest";
import { parseRoute, hrefOf, type Route } from "./route";
import { parseTargetTable, validateIngestRequest, type IngestConfig } from "./ingestUtils";

describe("connections routing and validation", () => {
  it("parses settings connections tab route", () => {
    const route = parseRoute("/settings/connections", "workspace", "ws-abc");
    expect(route).toEqual({
      screen: "settings",
      ws: "ws-abc",
      tab: "connections",
    });

    const href = hrefOf(route);
    expect(href).toBe("/settings/connections");
  });

  it("validates target table format in catalog.schema.table format", () => {
    expect(parseTargetTable("main.default.customers")).toEqual({
      catalog: "main",
      schema: "default",
      table: "customers",
    });

    expect(parseTargetTable("lake_dw.analytics_v2.daily_active_users")).toEqual({
      catalog: "lake_dw",
      schema: "analytics_v2",
      table: "daily_active_users",
    });

    expect(parseTargetTable("invalid-table-name")).toBeNull();
    expect(parseTargetTable("main.default")).toBeNull();
    expect(parseTargetTable("main.default.table.extra")).toBeNull();
    expect(parseTargetTable("")).toBeNull();
  });

  it("validates ingest request with connection source", () => {
    const validConfig: IngestConfig = {
      sourceType: "connection",
      connection: "prod_pg",
      target: "main.default.orders",
      mode: "replace",
    };
    expect(validateIngestRequest(validConfig).valid).toBe(true);

    const missingConnection: IngestConfig = {
      sourceType: "connection",
      target: "main.default.orders",
      mode: "replace",
    };
    const res = validateIngestRequest(missingConnection);
    expect(res.valid).toBe(false);
    expect(res.error).toContain("Connection is required");
  });
});

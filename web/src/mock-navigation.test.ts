import { describe, expect, it } from "vitest";
import { withMock } from "./route";

describe("mock navigation", () => {
  it("preserves mock mode for internal paths and existing query parameters", () => {
    expect(withMock("/agents?tab=tools#schema", "?mock=1")).toBe("/agents?tab=tools&mock=1#schema");
    expect(withMock("/agents?mock=0", "?mock=1")).toBe("/agents?mock=0");
  });
  it("does not enable mocks implicitly or modify external links", () => {
    expect(withMock("/agents", "?other=1")).toBe("/agents");
    expect(withMock("https://example.com/", "?mock=1")).toBe("https://example.com/");
    expect(withMock("//example.com/", "?mock=1")).toBe("//example.com/");
  });
});

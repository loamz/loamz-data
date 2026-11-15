import { describe, expect, it } from "vitest";
import { invocationSample } from "./sample";

describe("serving invocation examples", () => {
  it("uses the model signature", () => {
    expect(invocationSample({ inputs: '[{"name":"units","type":"long"},{"name":"city","type":"string"}]' })).toEqual({ dataframe_records: [{ units: 0, city: "" }] });
  });
  it("handles absent or invalid signatures", () => {
    expect(invocationSample({ inputs: "invalid" })).toEqual({ dataframe_records: [] });
    expect(invocationSample(null)).toEqual({ dataframe_records: [] });
  });
});

import { describe, expect, it } from "vitest";
import { hrefOf, parseRoute } from "./route";

describe("serving and features routes", () => {
  it("round trips lists and details", () => {
    for (const screen of ["serving", "features"] as const) {
      for (const id of [null, "one two"]) {
        const route = { screen, ws: "workspace", id };
        expect(parseRoute(hrefOf(route), "workspace", "workspace")).toEqual(route);
      }
    }
  });
});

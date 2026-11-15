import { expect, it } from "vitest";
import { foldersFromFiles } from "./paths";

it("lists the unique nested folders without treating filenames as folders", () => {
  expect(foldersFromFiles([{ path: "top.txt" }, { path: "docs/policies/a.md" }, { path: "docs/policies/b.md" }, { path: "docs/b.md" }])).toEqual(["docs", "docs/policies"]);
});

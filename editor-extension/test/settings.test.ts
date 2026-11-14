import { describe, expect, it } from "vitest";
import { SETTINGS_FILE, normalise, parseSettings, readSettings, serializeSettings, volumeForFile, writeSettings, type TextFiles } from "../src/settings";

function memory(initial: Record<string, string> = {}): TextFiles & { files: Record<string, string> } {
  const files = { ...initial };
  return {
    files,
    read: async (p) => files[p],
    write: async (p, t) => {
      files[p] = t;
    },
  };
}

describe("parseSettings", () => {
  it("reads what is there", () => {
    const s = parseSettings(JSON.stringify({ compute: "c1", computeName: "this-machine", outputVolume: "v1", codeVolumes: [{ path: "./Shared/", volume: "v2" }] }));
    expect(s).toEqual({ compute: "c1", computeName: "this-machine", outputVolume: "v1", codeVolumes: [{ path: "Shared", volume: "v2" }] });
  });

  it("drops damaged content and wrong types without throwing", () => {
    expect(parseSettings(undefined)).toEqual({});
    expect(parseSettings("{not json")).toEqual({});
    expect(parseSettings("[1,2]")).toEqual({});
    expect(parseSettings(JSON.stringify({ compute: 5, outputVolume: "", codeVolumes: [{ path: "a" }, "x", { path: "b", volume: "v" }] }))).toEqual({ codeVolumes: [{ path: "b", volume: "v" }] });
  });
});

describe("serializeSettings", () => {
  it("writes a fixed key order and a final newline", () => {
    const text = serializeSettings({ codeVolumes: [{ path: "Shared", volume: "v2" }], compute: "c1", computeName: "m" });
    expect(text.endsWith("}\n")).toBe(true);
    expect(Object.keys(JSON.parse(text))).toEqual(["compute", "computeName", "codeVolumes"]);
  });
  it("round trips", () => {
    const s = { compute: "c1", outputVolume: "v1", codeVolumes: [{ path: "a/b", volume: "v" }] };
    expect(parseSettings(serializeSettings(s))).toEqual(s);
  });
});

describe("read and write through a file system", () => {
  it("creates the file, then changes one key and keeps the others", async () => {
    const fs = memory();
    await writeSettings(fs, { compute: "c1", computeName: "this-machine" });
    expect(JSON.parse(fs.files[SETTINGS_FILE] ?? "")).toEqual({ compute: "c1", computeName: "this-machine" });
    await writeSettings(fs, { outputVolume: "v1" });
    expect(await readSettings(fs)).toEqual({ compute: "c1", computeName: "this-machine", outputVolume: "v1" });
  });

  it("removes a key set to undefined and survives a damaged file", async () => {
    const fs = memory({ [SETTINGS_FILE]: "oops" });
    await writeSettings(fs, { compute: "c1" });
    expect(await readSettings(fs)).toEqual({ compute: "c1" });
    await writeSettings(fs, { compute: undefined });
    expect(await readSettings(fs)).toEqual({});
  });
});

describe("volumeForFile", () => {
  const s = { codeVolumes: [{ path: "Shared", volume: "v-shared" }, { path: "Shared/team", volume: "v-team" }, { path: "Home", volume: "v-home" }] };
  it("finds the volume and the path inside it", () => {
    expect(volumeForFile(s, "Shared/common/clean.py")).toEqual({ volume: "v-shared", path: "common/clean.py" });
    expect(volumeForFile(s, "Home/etl/daily.py")).toEqual({ volume: "v-home", path: "etl/daily.py" });
  });
  it("the longest folder wins", () => {
    expect(volumeForFile(s, "Shared/team/x.py")).toEqual({ volume: "v-team", path: "x.py" });
  });
  it("nothing outside a code volume, or by climbing out of one", () => {
    expect(volumeForFile(s, "scratch/x.py")).toBeUndefined();
    expect(volumeForFile(s, "Shared/../scratch/x.py")).toBeUndefined();
    expect(volumeForFile(s, "SharedX/x.py")).toBeUndefined();
    expect(volumeForFile(s, "Shared")).toBeUndefined();
  });
  it("accepts backslashes and leading dots", () => {
    expect(volumeForFile(s, ".\\Home\\a.py")).toEqual({ volume: "v-home", path: "a.py" });
    expect(normalise("./a//b/")).toBe("a/b");
  });
});

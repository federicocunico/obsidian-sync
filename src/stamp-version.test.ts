import { describe, expect, it } from "vitest";
// @ts-expect-error -- plain ESM script without type declarations
import { parseTag, stampCargo, stampJson } from "../scripts/stamp-version.mjs";

describe("stamp-version (release from any pushed tag)", () => {
  it("accepts vX.Y.Z and numeric pre-releases only", () => {
    expect(parseTag("v0.3.0")).toBe("0.3.0");
    expect(parseTag("1.2.3")).toBe("1.2.3");
    expect(parseTag("v0.3.0-1")).toBe("0.3.0-1");
    for (const bad of ["v0.3", "v0.3.0-rc.1", "latest", "", "v1.2.3.4"]) expect(() => parseTag(bad)).toThrow();
  });

  it("writes the version into JSON manifests", () => {
    const out = stampJson('{"name":"x","version":"0.1.0"}', "0.3.0");
    expect(JSON.parse(out).version).toBe("0.3.0");
    expect(out.endsWith("\n")).toBe(true);
  });

  it("changes only the [package] version of Cargo.toml", () => {
    const toml = '[package]\nname = "a"\nversion = "0.2.1"\n\n[dependencies]\nfoo = { version = "1" }\n';
    const out = stampCargo(toml, "0.3.0");
    expect(out).toContain('[package]\nname = "a"\nversion = "0.3.0"\n');
    expect(out).toContain('foo = { version = "1" }');
    expect(() => stampCargo("[dependencies]\nversion = \"1\"\n", "0.3.0")).toThrow();
  });
});

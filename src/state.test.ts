import { describe, expect, it, vi } from "vitest";

vi.mock("./api", () => ({ api: {} }));
const { applyTheme, sortVaults } = await import("./state");
import type { Vault, VaultStatus } from "./types";

const v = (name: string, extra: Partial<Vault> = {}): Vault => ({
  id: name, name, account_id: "a", remote_path: `O/${name}`, local_path: `/v/${name}`, interval_min: 5,
  closed_interval_min: 5, extra_excludes: [], added_at: null, group_id: null, ...extra,
});
const st = (id: string, last_success_at: string | null): VaultStatus => ({
  id, paused: null, last: null, initialized: true, consecutive_transient: 0, final_retry_pending: false,
  queued: false, next_periodic_at: null, last_success_at, unresolved_conflicts: [],
});
const names = (xs: Vault[]) => xs.map((x) => x.name);

describe("sortVaults", () => {
  const vaults = [v("personale"), v("Lavoro"), v("archivio 10"), v("archivio 9")];

  it("sorts by name, case-insensitively, both ways", () => {
    expect(names(sortVaults(vaults, [], { key: "name", desc: false }, () => ""))).toEqual(["archivio 9", "archivio 10", "Lavoro", "personale"]);
    expect(names(sortVaults(vaults, [], { key: "name", desc: true }, () => ""))).toEqual(["personale", "Lavoro", "archivio 10", "archivio 9"]);
  });

  it("sorts by last successful sync with missing values last in either direction", () => {
    const s = [st("Lavoro", "2026-12-02T14:32:00Z"), st("personale", "2026-12-02T09:10:00Z")];
    const xs = [v("Nuovo"), v("personale"), v("Lavoro")];
    expect(names(sortVaults(xs, s, { key: "last_success", desc: true }, () => ""))).toEqual(["Lavoro", "personale", "Nuovo"]);
    expect(names(sortVaults(xs, s, { key: "last_success", desc: false }, () => ""))).toEqual(["personale", "Lavoro", "Nuovo"]);
  });

  it("sorts by date added and by provider, ties by name", () => {
    const xs = [v("B", { added_at: "2026-03-03T00:00:00Z" }), v("A", { added_at: "2026-01-01T00:00:00Z" }), v("C")];
    expect(names(sortVaults(xs, [], { key: "added", desc: false }, () => ""))).toEqual(["A", "B", "C"]);
    expect(names(sortVaults(xs, [], { key: "added", desc: true }, () => ""))).toEqual(["B", "A", "C"]);
    const prov = (x: Vault) => (x.name === "B" ? "Dropbox" : x.name === "C" ? "" : "OneDrive");
    expect(names(sortVaults(xs, [], { key: "provider", desc: false }, prov))).toEqual(["B", "A", "C"]);
  });
});

describe("applyTheme", () => {
  it("forces light or dark and removes the attribute for system", () => {
    const root = { dataset: {} as DOMStringMap };
    applyTheme("dark", root);
    expect(root.dataset.theme).toBe("dark");
    applyTheme("light", root);
    expect(root.dataset.theme).toBe("light");
    applyTheme("system", root);
    expect(root.dataset.theme).toBeUndefined();
  });
});

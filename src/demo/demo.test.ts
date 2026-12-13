import { describe, expect, it } from "vitest";
import type { Config, RemoteEntry, StatusDto } from "../types";
import { updateBannerModel } from "../update";
import { demoData, demoUpdate } from "./fixtures";
import { demoHandler } from "./index";

describe("demo mode", () => {
  const now = new Date("2026-12-02T15:00:00Z");

  it("answers the commands the README screens use", () => {
    const handle = demoHandler(demoData(now));
    const status = handle("get_status") as StatusDto;
    expect(status.coord?.vaults).toHaveLength(5);
    expect((handle("get_config") as Config).library.groups.map((g) => g.name)).toEqual(["Work & study", "Home"]);
    expect(handle("list_profiles")).toHaveLength(2);
    const listing = handle("list_remote", { accountId: "dbx", path: null }) as RemoteEntry[];
    expect(listing.filter((e) => e.is_vault).map((e) => e.name)).toContain("Personal");
    expect(handle("some_unknown_command")).toBeNull();
  });

  it("keeps library changes in memory", () => {
    const handle = demoHandler(demoData(now));
    const cfg = handle("set_vault_group", { vaultId: "archive", groupId: "home" }) as Config;
    expect(cfg.vaults.find((v) => v.id === "archive")?.group_id).toBe("home");
    expect((handle("set_theme", { theme: "dark" }) as Config).appearance.theme).toBe("dark");
    expect((handle("get_config") as Config).appearance.theme).toBe("dark");
  });

  it("has update banner states for the screenshots", () => {
    const data = demoData(now);
    const handle = demoHandler(data);
    expect(handle("check_update")).toEqual({ result: "up_to_date", current: "0.3.0" });
    data.status.update = demoUpdate("downloading");
    const banner = updateBannerModel((handle("get_status") as StatusDto).update, { dismissed: false, error: null });
    expect(banner?.progress?.label).toBe("40% · 12 of 30 MB");
    expect(updateBannerModel(demoUpdate("ready"), { dismissed: false, error: null })?.actions).toEqual(["install", "later", "notes"]);
    handle("set_update_prefs", { autoDownload: false });
    expect((handle("get_config") as Config).updates.auto_download).toBe(false);
  });

  it("uses only fictional identities", () => {
    const text = JSON.stringify({ ...demoData(now), update: demoUpdate("ready") });
    for (const email of text.match(/[\w.+-]+@[\w.-]+/g) ?? []) expect(email).toMatch(/@example\.com$/);
    expect(text).not.toMatch(/feder|cunico/i);
  });
});

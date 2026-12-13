import { describe, expect, it, vi } from "vitest";
import type { UpdateCheckResult, UpdatePhase, UpdateStatus } from "./types";
import {
  checkResultText, downloadProgressText, manualUpdateCheck, runUpdateAction, saveAutoDownload, updateBannerModel,
  type UpdateUi,
} from "./update";

const MB = 1024 * 1024;
const status = (phase: UpdatePhase, extra: Partial<UpdateStatus> = {}, info: Partial<UpdateStatus["info"]> = {}): UpdateStatus => ({
  info: {
    version: "1.3.0", current: "1.2.0", page_url: "https://github.com/o/r/releases/tag/v1.3.0",
    installer: { name: "x_1.3.0_x64-setup.exe", url: "https://github.com/o/r/releases/download/v1.3.0/x", size: 30 * MB, sha256: "ab" },
    install_kind: "nsis", ...info,
  },
  phase, auto_download: true, release_build: true, ...extra,
});
const ui = (extra: Partial<UpdateUi> = {}): UpdateUi => ({ dismissed: false, error: null, ...extra });
const deps = () => ({
  downloadUpdate: vi.fn<(v: string) => Promise<void>>(async () => undefined),
  cancelUpdateDownload: vi.fn(async () => undefined),
  installUpdate: vi.fn<(v: string) => Promise<void>>(async () => undefined),
  openUpdate: vi.fn(async () => undefined),
});

describe("update banner", () => {
  it("progress text", () => {
    expect(downloadProgressText(12 * MB, 30 * MB)).toBe("40% · 12 of 30 MB");
    expect(downloadProgressText(30 * MB, 30 * MB)).toBe("100% · 30 of 30 MB");
    expect(downloadProgressText(0, 0)).toBe("0% · 0.0 of 0.0 MB");
    expect(downloadProgressText(2.5 * MB, 5 * MB)).toBe("50% · 2.5 of 5.0 MB");
  });

  it("nothing to show", () => {
    expect(updateBannerModel(null, ui())).toBeNull();
  });

  it("available: Download only when automatic download is off or after a failure", () => {
    const on = updateBannerModel(status({ phase: "available" }), ui())!;
    expect(on.text).toBe("Version 1.3.0 is available.");
    expect(on.actions).toEqual(["notes"]);
    expect(updateBannerModel(status({ phase: "available" }, { auto_download: false }), ui())!.actions).toEqual(["download", "notes"]);
    const refused = updateBannerModel(status({ phase: "available" }), ui({ error: "file no longer valid" }))!;
    expect(refused.actions).toEqual(["download", "notes"]);
    expect(refused.error).toBe("file no longer valid");
  });

  it("no installer or a dev build: release notes only", () => {
    expect(updateBannerModel(status({ phase: "available" }, { auto_download: false }, { installer: null, install_kind: null }), ui())!.actions)
      .toEqual(["notes"]);
    expect(updateBannerModel(status({ phase: "available" }, { auto_download: false, release_build: false }), ui())!.actions)
      .toEqual(["notes"]);
  });

  it("downloading: determinate progress and Cancel", () => {
    const m = updateBannerModel(status({ phase: "downloading", done: 12 * MB, total: 30 * MB }), ui())!;
    expect(m.text).toBe("Downloading 1.3.0…");
    expect(m.progress).toEqual({ done: 12 * MB, total: 30 * MB, label: "40% · 12 of 30 MB" });
    expect(m.actions).toEqual(["cancel", "notes"]);
  });

  it("ready: Restart to update and Later, with the install note per kind", () => {
    const m = updateBannerModel(status({ phase: "ready" }), ui())!;
    expect(m.text).toBe("Version 1.3.0 is ready to install.");
    expect(m.actions).toEqual(["install", "later", "notes"]);
    expect(m.note).toBeNull();
    expect(updateBannerModel(status({ phase: "ready" }, {}, { install_kind: "msi" }), ui())!.note).toContain("Windows will ask for permission");
    expect(updateBannerModel(status({ phase: "ready" }, {}, { install_kind: "dmg" }), ui())!.note).toContain("Applications");
  });

  it("failed: Retry; cancelled: paused with Download (resumes the partial file)", () => {
    const f = updateBannerModel(status({ phase: "failed", message: "the downloaded file was not valid", cancelled: false }), ui())!;
    expect(f.tone).toBe("warn");
    expect(f.text).toContain("the downloaded file was not valid");
    expect(f.actions).toEqual(["retry", "notes"]);
    const c = updateBannerModel(status({ phase: "failed", message: "", cancelled: true }), ui())!;
    expect(c.text).toBe("Download paused.");
    expect(c.actions).toEqual(["download", "notes"]);
  });

  it("installing: no actions but the release notes, not dismissible", () => {
    const m = updateBannerModel(status({ phase: "installing" }), ui())!;
    expect(m.text).toBe("Finishing sync, then installing…");
    expect(m.actions).toEqual(["notes"]);
    expect(m.dismissible).toBe(false);
  });

  it("buttons call the right command with the version", async () => {
    const st = status({ phase: "ready" });
    for (const [action, fn, args] of [
      ["download", "downloadUpdate", ["1.3.0"]], ["retry", "downloadUpdate", ["1.3.0"]], ["resume", "downloadUpdate", ["1.3.0"]],
      ["cancel", "cancelUpdateDownload", []], ["install", "installUpdate", ["1.3.0"]], ["notes", "openUpdate", []],
    ] as const) {
      const d = deps();
      await runUpdateAction(action, st, ui(), d);
      expect(d[fn]).toHaveBeenCalledWith(...args);
      const others = (Object.keys(d) as (keyof typeof d)[]).filter((k) => k !== fn);
      for (const k of others) expect(d[k]).not.toHaveBeenCalled();
    }
  });

  it("a refused install is shown in the banner, with Download again", async () => {
    const d = deps();
    d.installUpdate.mockRejectedValueOnce("the downloaded file is no longer valid");
    const u = ui();
    await runUpdateAction("install", status({ phase: "ready" }), u, d);
    expect(u.error).toBe("the downloaded file is no longer valid");
    expect(updateBannerModel(status({ phase: "available" }), u)!.actions).toEqual(["download", "notes"]);
  });

  it("✕ or Later hides it until a manual check, while the download goes on", async () => {
    const u = ui();
    const d = deps();
    await runUpdateAction("later", status({ phase: "ready" }), u, d);
    expect(updateBannerModel(status({ phase: "ready" }), u)).toBeNull();
    // ✕ sets the same flag; a later automatic check (same status) keeps it hidden.
    expect(updateBannerModel(status({ phase: "downloading", done: 1, total: 2 }), u)).toBeNull();
    expect(d.cancelUpdateDownload).not.toHaveBeenCalled();
    const st = status({ phase: "downloading", done: 1, total: 2 });
    await manualUpdateCheck(u, async () => ({ result: "available", status: st }));
    expect(updateBannerModel(st, u)).not.toBeNull();
  });
});

describe("manual check", () => {
  it("says each result", async () => {
    const results: [UpdateCheckResult, string, string][] = [
      [{ result: "up_to_date", current: "1.3.0" }, "ok", "Obsidian Manager 1.3.0 is the latest version."],
      [{ result: "available", status: status({ phase: "available" }) }, "info", "Version 1.3.0 is available."],
      [{ result: "failed", message: "GitHub could not be reached" }, "error", "The check failed: GitHub could not be reached"],
    ];
    for (const [r, tone, text] of results) {
      const got = await manualUpdateCheck(ui({ dismissed: true }), async () => r);
      expect(checkResultText(got)).toEqual({ tone, text });
    }
  });

  it("a rejected command becomes a failed result", async () => {
    const u = ui({ dismissed: true });
    const r = await manualUpdateCheck(u, async () => Promise.reject("offline"));
    expect(r).toEqual({ result: "failed", message: "offline" });
    expect(u.dismissed).toBe(false);
  });

  it("the automatic-download checkbox saves the preference", async () => {
    const save = vi.fn<(on: boolean) => Promise<void>>(async () => undefined);
    const cfg = { theme: "x", updates: { auto_download: true } };
    const off = await saveAutoDownload(cfg, false, save);
    expect(save).toHaveBeenCalledWith(false);
    expect(off).toEqual({ config: { theme: "x", updates: { auto_download: false } }, error: null });
    const failed = await saveAutoDownload(cfg, false, async () => Promise.reject("disk full"));
    expect(failed).toEqual({ config: cfg, error: "disk full" });
  });
});

import { describe, expect, it } from "vitest";
import { bytes, duration, needsRecovery, outcomeTone, parseExcludes, parseInterval, parseRoute, progressFraction, statusLine } from "./format";
import type { CoordStatus, RunSummary } from "./types";

const base: CoordStatus = {
  running: null, progress: null, paused: null, last: null, initialized: true, obsidian_running: false,
  consecutive_transient: 0, final_retry_pending: false, quitting: false, engine_error: null, next_periodic_at: null,
};
const run = (o: RunSummary["outcome"]): RunSummary => ({
  id: "i", kind: "periodic", started_at: "2026-11-29T14:32:00Z", duration_ms: 1, outcome: o, cause: null,
  warnings: [], blocked: null, uploads: 0, downloads: 0, bytes: 0, conflicts: [], hazards: [], preview: null, log_file: "l",
});

describe("format", () => {
  it("bytes and durations", () => {
    expect(bytes(512)).toBe("512 B");
    expect(bytes(1536)).toBe("1.5 KB");
    expect(bytes(5 * 1024 ** 3)).toBe("5.0 GB");
    expect(bytes(null)).toBe("?");
    expect(duration(250)).toBe("250 ms");
    expect(duration(61_000)).toBe("1 min 1 s");
  });

  it("interval validation matches the onboarding spec", () => {
    expect(parseInterval("5")).toEqual({ ok: true, value: 5 });
    expect(parseInterval("120")).toEqual({ ok: true, value: 120 });
    for (const bad of ["0", "500", "1.5", "", "abc", "-3"]) {
      const r = parseInterval(bad);
      expect(r.ok).toBe(false);
      if (!r.ok) expect(r.error).toContain("1 to 120");
    }
  });

  it("routes", () => {
    expect(parseRoute("#/wizard")).toBe("wizard");
    expect(parseRoute("#/recovery?x=1")).toBe("recovery");
    expect(parseRoute("#/nope")).toBe("status");
    expect(parseRoute("")).toBe("status");
  });

  it("status line", () => {
    expect(statusLine({ ...base, running: "manual" })).toBe("Syncing…");
    expect(statusLine({ ...base, paused: "needs_resync" })).toBe("Sync paused — action required");
    expect(statusLine({ ...base, last: run("Success") })).toMatch(/^Last sync: .* ✓$/);
    expect(statusLine({ ...base, last: run("TransientError") })).toMatch(/^Last sync failed: /);
  });

  it("progress fraction prefers bytes, then files", () => {
    const p = { job: "x", phase: "transferring" as const, bytes: 50, total_bytes: 200, transfers: 1, total_transfers: 40, current_file: null };
    expect(progressFraction(p)).toBe(0.25);
    expect(progressFraction({ ...p, total_bytes: 0 })).toBe(1 / 40);
    expect(progressFraction({ ...p, total_bytes: 0, total_transfers: 0 })).toBeNull();
  });

  it("tones, recovery outcomes, excludes", () => {
    expect(outcomeTone("Success")).toBe("ok");
    expect(outcomeTone("SuccessWithConflicts")).toBe("warn");
    expect(outcomeTone("AuthError")).toBe("error");
    expect(needsRecovery("NeedsResync")).toBe(true);
    expect(needsRecovery("TransientError")).toBe(false);
    expect(parseExcludes("*.pdf\n\n  Private/**  \r\n")).toEqual(["*.pdf", "Private/**"]);
  });
});

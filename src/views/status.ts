// Status window (obsidian-launcher spec: standard launch sequence): the vault being synced
// before Obsidian opens, the pre-launch decision, and the Obsidian install/registration guidance.
import { api, errText } from "../api";
import { banner, brandMark, button, clear, copyText, h } from "../dom";
import { bootLabel, bytes, outcomeLabel, progressFraction, progressText } from "../format";
import type { View } from "../main";
import { ctx, go, vaultName } from "../state";
import { S } from "../strings";
import type { OpenResult } from "../types";

export function obsidianGuidance(r: OpenResult): HTMLElement | null {
  if (!r.installed) {
    return banner("warn", S.obsidian.notInstalled, " ", button(S.obsidian.download, () => void api.openExternal("obsidian_download"), "small"));
  }
  if (r.registration === "not_registered") {
    const copy = button(S.obsidian.copy, async () => {
      if (await copyText(r.vault_path)) copy.textContent = S.obsidian.copied;
    }, "small");
    return banner("info", S.obsidian.notRegistered, " ", h("code", {}, r.vault_path), " ", copy);
  }
  return null;
}

export function statusView(root: HTMLElement, params: URLSearchParams, guidance: () => OpenResult | null): View {
  let error: string | null = null;

  function render() {
    const boot = ctx.status.boot;
    const c = ctx.status.coord;
    const vault = boot.stage === "syncing" || boot.stage === "decision" ? boot.vault : params.get("vault") ?? c?.running_vault ?? null;
    const p = vault ? ctx.progress.get(vault) ?? (c?.running_vault === vault ? c.progress : null) : null;
    const f = p ? progressFraction(p) : null;
    const g = guidance();
    const title = bootLabel(boot, vaultName) || (c?.running_vault ? `${S.boot.syncing} ${vaultName(c.running_vault)}` : S.app);
    const parts: (Node | null)[] = [
      h("div", { class: "status-head" }, brandMark(40), h("h1", {}, title)),
    ];
    if (ctx.status.engine_error) parts.push(banner("error", ctx.status.engine_error));
    if (c?.quitting) parts.push(banner("info", "Finishing sync…"));
    if (p && c?.running) {
      parts.push(h("div", { class: "progress-block" },
        h("div", { class: "row between small" }, h("span", { class: "ellipsis" }, progressText(p)),
          p.total_bytes ? h("span", {}, `${bytes(p.bytes)} of ${bytes(p.total_bytes)}`) : null),
        h("div", { class: "bar big" }, h("div", { style: `width:${Math.round((f ?? 0.03) * 100)}%` }))));
    }
    if (g) parts.push(obsidianGuidance(g));
    if (boot.stage === "decision") {
      const s = boot.summary;
      parts.push(banner("error", h("strong", {}, outcomeLabel[s.outcome]), s.cause && !s.cause.cause.startsWith(outcomeLabel[s.outcome]) ? ` — ${s.cause.cause}` : ""));
      if (s.cause?.fixes.length) parts.push(h("ul", { class: "fixes" }, s.cause.fixes.map((x) => h("li", {}, x))));
      parts.push(h("div", { class: "row" },
        button("Retry", () => void api.prelaunchAction("retry", boot.vault), "primary"),
        button("Open Obsidian anyway", () => void api.prelaunchAction("open_anyway", boot.vault).catch((e) => { error = errText(e); render(); })),
        button("View log", () => go(`#/logs?file=${encodeURIComponent(s.log_file)}`)),
        button("Review vault", () => go(`#/vault?vault=${boot.vault}`))));
    } else {
      parts.push(h("div", { class: "row" },
        button("Show vaults", () => go("#/library")),
        button("Hide", () => void api.hideWindow())));
    }
    if (error) parts.push(banner("error", error));
    clear(root, h("div", { class: "narrow" }, ...parts));
  }

  render();
  return { update: render };
}

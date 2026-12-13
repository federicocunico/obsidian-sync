// Shared update banner (design D9) for the Library and Settings: available, downloading,
// ready, failed and installing, with "Release notes" in every state and ✕ for the session.
import { api } from "../api";
import { button, h } from "../dom";
import { ctx } from "../state";
import { S } from "../strings";
import { runUpdateAction, updateBannerModel, type UpdateAction } from "../update";

const PRIMARY: Partial<Record<UpdateAction, true>> = { download: true, retry: true, resume: true, install: true };

/** The banner for the current update status, or null; `rerender` redraws the hosting view. */
export function updateBanner(rerender: () => void): HTMLElement | null {
  const st = ctx.status.update;
  const m = updateBannerModel(st, ctx.updateUi);
  if (!st || !m) return null;
  const run = (a: UpdateAction) => void runUpdateAction(a, st, ctx.updateUi, api).then(rerender);
  return h("div", { class: `banner ${m.tone} update-banner`, role: "status", "data-update-banner": "" },
    h("div", { class: "update-banner-head" },
      h("span", { class: "grow strong" }, m.text),
      m.dismissible
        ? h("button", {
          type: "button", class: "small update-dismiss", "aria-label": S.update.dismiss, title: S.update.dismiss,
          onclick: () => {
            ctx.updateUi.dismissed = true;
            rerender();
          },
        }, "✕")
        : null),
    m.progress
      ? h("div", { class: "progress-block" },
        h("progress", { max: m.progress.total || 1, value: m.progress.done, "aria-label": m.text }),
        h("span", { class: "small" }, m.progress.label))
      : null,
    m.note ? h("p", { class: "small" }, m.note) : null,
    m.error ? h("p", { class: "small", role: "alert" }, m.error) : null,
    h("div", { class: "row" }, m.actions.map((a) => {
      const b = button(S.update.actions[a], () => run(a), PRIMARY[a] ? "small primary" : "small");
      b.dataset.updateAction = a;
      return b;
    })));
}

/** Download progress: redraws only the banners on screen (cheap, up to 4 times a second). */
export function refreshUpdateBanners(rerender: () => void): void {
  for (const el of document.querySelectorAll("[data-update-banner]")) {
    // Keep keyboard focus on the same button (e.g. "Cancel") across redraws.
    const focused = el.contains(document.activeElement) ? (document.activeElement as HTMLElement).dataset.updateAction : undefined;
    const next = updateBanner(rerender);
    if (!next) {
      el.remove();
      continue;
    }
    el.replaceWith(next);
    if (focused) next.querySelector<HTMLElement>(`[data-update-action="${focused}"]`)?.focus();
  }
}

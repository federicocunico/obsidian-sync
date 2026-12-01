// Welcome and "Connect an account" (approved mockup "1 · Welcome & connect account";
// onboarding spec: account step, then the vault browser).
import { api } from "../api";
import { banner, brandMark, button, clear, h } from "../dom";
import type { View } from "../main";
import { ctx, go, vaultName } from "../state";
import { S } from "../strings";
import type { Profile, ProviderDto } from "../types";
import { Checker, googleForm, Login, megaForm, providerCard, type Form } from "./connect";

export function welcomeView(root: HTMLElement, params: URLSearchParams, firstRun: boolean): View {
  let providers: ProviderDto[] = [];
  let open: "google" | "mega" | null = (params.get("provider") as "google" | "mega" | null) ?? null;
  let connected: Profile | null = null;
  const login = new Login(() => render());
  const checker = new Checker(() => render());
  let checkFailed = false;
  let form: { key: string; f: Form } | null = null;

  function currentForm(mega: ProviderDto | undefined): HTMLElement | null {
    if (open === null) {
      form = null;
      return null;
    }
    if (form?.key !== open) {
      const close = () => { open = null; render(); };
      const f = open === "google"
        ? googleForm(login, (p) => void afterLogin(p), close)
        : megaForm(login, mega?.warning ?? "", (p) => void afterLogin(p), close);
      form = { key: open, f };
    } else form.f.refresh();
    return form.f.el;
  }

  async function afterLogin(p: Profile | null) {
    if (!p) return;
    connected = p;
    open = null;
    const r = await checker.run(p.id).catch(() => null);
    checkFailed = !r?.passed;
    if (r?.passed) go(`#/browser?account=${p.id}`);
    else render();
  }

  function decisionNotice(): HTMLElement | null {
    const b = ctx.status.boot;
    if (b.stage !== "onboarding" || b.decision.kind !== "onboarding") return null;
    const d = b.decision;
    if (d.step === "initial_resync" && d.vault) {
      return banner("warn", d.notice ?? `The first sync of “${vaultName(d.vault)}” did not complete. `,
        button("Continue", () => go(`#/vault?vault=${d.vault}`), "small"));
    }
    if (d.step === "choose_vault") {
      return banner("info", "Your account is connected. ", button("Choose a vault", () => go("#/browser"), "small"));
    }
    return d.notice ? banner("warn", d.notice) : null;
  }

  function render() {
    // A provider without a public app in this build is not offered (Dropbox falls back to
    // rclone's own app, so it is always available).
    const main = providers.filter((p) => p.tier === "main" && (p.one_click || p.kind === "dropbox_oauth"));
    const mega = providers.find((p) => p.kind === "mega");
    const head = firstRun
      ? h("div", { class: "hero" },
        brandMark(64),
        h("h1", {}, "Welcome to Obsidian Manager"),
        h("p", { class: "lead" }, "Keep your Obsidian vaults in your own cloud. Connect an account, pick a vault, and it opens in Obsidian — synced."),
        h("p", { class: "pill neutral" }, S.unofficial))
      : h("div", {}, h("a", { href: "#/library", class: "back" }, "← Vaults"));
    clear(root, h("div", { class: "narrow" },
      head,
      decisionNotice(),
      h("h2", {}, "Connect an account"),
      connected
        ? h("div", { class: "card" },
          h("p", {}, "Connected ", h("strong", {}, connected.identity ?? connected.label), ". Checking access to the vault folder…"),
          checker.view(),
          checkFailed ? h("div", { class: "row" },
            button("Retry", () => void afterLogin(connected), "primary", checker.running),
            button("Choose another account", () => { connected = null; checkFailed = false; render(); })) : null)
        : h("div", { class: "stack" },
          h("div", { class: "provider-grid" }, main.map((p) => providerCard(p, () => {
            void login.run(() => api.startOauth({ kind: p.kind, label: S.provider[p.kind] })).then(afterLogin);
          }, login.busy))),
          open === null ? login.status() : null,
          h("details", { class: "card more", open: firstRun || open !== null ? true : undefined },
            h("summary", {}, "More providers"),
            h("div", { class: "more-row" },
              h("span", { class: "strong w140" }, "Google Drive"), h("span", { class: "tag" }, "ADVANCED"),
              h("span", { class: "muted grow" }, "Needs your own Google OAuth client (about 10 minutes, once). Guided."),
              button("Set up", () => { open = "google"; render(); }, "link")),
            h("div", { class: "sep" }),
            h("div", { class: "more-row" },
              h("span", { class: "strong w140" }, "MEGA"), h("span", { class: "tag warn" }, "EXPERIMENTAL"),
              h("span", { class: "muted grow" }, "Email and password. Accounts with two-step verification can’t sync in the background."),
              button("Connect", () => { open = "mega"; render(); }, "link"))),
          currentForm(mega)),
      h("p", { class: "muted small" }, S.privacy, " ", h("a", { href: "#", onclick: (e: Event) => { e.preventDefault(); void api.openExternal("privacy"); } }, "Privacy"))));
  }

  void api.listProviders().then((p) => {
    providers = p;
    render();
  });
  render();
  return {
    update: () => {
      const a = document.activeElement;
      if (a && root.contains(a) && a.tagName === "INPUT") return;
      if (ctx.status.boot.stage === "onboarding") render();
    },
    dispose: () => {
      login.dispose();
      checker.dispose();
    },
  };
}

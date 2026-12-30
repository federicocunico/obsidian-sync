// Frame of the app: shows the screen of the current address and keeps it up to date.
import type { Model } from "../app/model";
import { addVault, chooseFolder, home, settings, welcome } from "./home";
import { clear, h, messageOf, toast } from "./kit";
import { back, parseRoute, replace, to, visit, wasReplaced } from "./nav";
import { editScreen, fileScreen, noteScreen } from "./note";
import type { Screen } from "./screen";
import { conflictScreen, searchScreen, syncScreen, vaultScreen } from "./vault";

export interface AppUpdate {
  /** Switch to the new version. */
  accept(): void;
}

export class App {
  private screen: Screen | null = null;
  private readonly notices = h("div", { class: "app-notices" });
  private readonly stage = h("div", {});
  private readonly scroll = new Map<string, number>();
  private current = "";
  private showing: Promise<void> = Promise.resolve();

  constructor(private readonly model: Model, root: HTMLElement, private loginError: string | null) {
    clear(root, this.notices, this.stage);
    model.on((e) => {
      if (e.type === "notice") return toast(e.text);
      if (e.type === "vaults" && !this.fits()) return this.show();
      this.screen?.update?.(e);
    });
    window.addEventListener("hashchange", () => this.show());
    document.addEventListener("click", (e) => {
      const a = (e.target as HTMLElement).closest<HTMLAnchorElement>("a[data-back]");
      if (!a) return;
      e.preventDefault();
      back(a.getAttribute("href")!);
    });
    // The app restores positions itself: the content is drawn later than the browser expects.
    history.scrollRestoration = "manual";
    this.show();
  }

  private welcoming = false;
  /** Whether the kind of screen (welcome or app) still matches the login. */
  private fits(): boolean {
    return this.welcoming === (!this.model.login && !this.model.vaults.length);
  }

  private show(): void {
    this.showing = this.showing.then(() => this.build()).catch((e) => toast(messageOf(e)));
  }

  private async build(): Promise<void> {
    const hash = location.hash || to.home();
    if (this.current) this.scroll.set(this.current, window.scrollY);
    const direction = visit(hash, wasReplaced());
    await this.screen?.leave?.();
    this.screen = null;
    const next = this.make(hash);
    if (!next) return;
    this.screen = next;
    this.current = hash;
    clear(this.stage, next.el);
    window.scrollTo(0, 0);
    if (direction === "back") {
      const y = this.scroll.get(hash) ?? 0;
      await (next as Screen & { ready?: Promise<unknown> }).ready;
      // Lists are drawn from the database: wait until the page is long enough, but not forever.
      for (let i = 0; i < 20 && y && document.documentElement.scrollHeight < y + window.innerHeight; i++) await new Promise((r) => setTimeout(r, 16));
      window.scrollTo(0, y);
    }
  }

  private make(hash: string): Screen | null {
    const m = this.model;
    this.welcoming = !m.login && !m.vaults.length;
    if (this.welcoming) {
      const s = welcome(m, this.loginError);
      this.loginError = null;
      return s;
    }
    if (this.loginError) {
      toast(this.loginError);
      this.loginError = null;
    }
    const r = parseRoute(hash);
    if (r.name === "home") return home(m);
    if (r.name === "add") return addVault(m);
    if (r.name === "folder") return chooseFolder(m);
    if (r.name === "settings") return settings(m);
    const v = m.vaults.find((x) => x.id === r.vault);
    if (!v) {
      replace(to.home());
      return null;
    }
    switch (r.name) {
      case "vault": return vaultScreen(m, v, r.folder);
      case "search": return searchScreen(m, v, r.query);
      case "note": return noteScreen(m, v, r.key, r.anchor);
      case "edit": return editScreen(m, v, r.key);
      case "file": return fileScreen(m, v, r.key);
      case "sync": return syncScreen(m, v);
      case "conflict": return conflictScreen(m, v, r.path);
    }
  }

  /** Offer a new version; the open edit is saved before switching. */
  offerUpdate(u: AppUpdate): void {
    clear(this.notices, h("div", { class: "update", role: "status" }, h("span", { class: "grow" }, "A new version is ready."),
      h("button", { type: "button", class: "primary", onclick: () => void Promise.resolve(this.screen?.leave?.()).then(() => u.accept()) }, "Update"),
      h("button", { type: "button", onclick: () => clear(this.notices) }, "Later")));
  }
}

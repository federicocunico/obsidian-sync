// Screens outside a vault: welcome and login, the vaults on the phone, adding one, settings.
import type { Model } from "../app/model";
import { NOTICE, REPO_URL } from "../config";
import { isKind } from "../dropbox/errors";
import { banner, brand, button, clear, confirmSheet, count, h, header, icon, isInstalled, isIos, messageOf, sheet, size, spinner, toast } from "./kit";
import { back, go, replace, to } from "./nav";
import { soon, statusLine, vaultStatus, type Screen } from "./screen";

interface InstallPrompt extends Event {
  prompt(): Promise<void>;
}
let installPrompt: InstallPrompt | null = null;
if (typeof window !== "undefined") {
  window.addEventListener("beforeinstallprompt", (e) => {
    e.preventDefault();
    installPrompt = e as InstallPrompt;
    document.querySelector<HTMLElement>("#install")?.removeAttribute("hidden");
  });
}

const redirectUri = (): string => `${location.origin}/`;

async function loginWithCode(m: Model): Promise<void> {
  const url = await m.startLogin(null);
  await sheet<void>("Log in with a code", (close) => {
    const input = h("input", { type: "text", autocomplete: "off", autocapitalize: "off", spellcheck: "false", "aria-label": "Code from Dropbox", placeholder: "Paste the code here" });
    const error = h("p", { class: "error-text", role: "alert" });
    const connect = button("Connect", async () => {
      if (!input.value.trim()) return void (error.textContent = "Paste the code that Dropbox shows.");
      connect.disabled = true;
      error.textContent = "";
      try {
        await m.connect(input.value);
        close();
      } catch (e) {
        error.textContent = messageOf(e);
        connect.disabled = false;
      }
    }, "primary");
    return [
      h("ol", { class: "steps" },
        h("li", {}, "Open Dropbox, log in and tap Allow."),
        h("li", {}, "Copy the code that Dropbox shows."),
        h("li", {}, "Come back here and paste it.")),
      h("a", { class: "button", href: url, target: "_blank", rel: "noopener" }, "Open Dropbox"),
      input, error,
      h("div", { class: "sheet-actions" }, connect, button("Cancel", () => close())),
    ];
  });
}

const connectRedirect = async (m: Model): Promise<void> => void location.assign(await m.startLogin(redirectUri()));

function loginButtons(m: Model, label: string): HTMLElement {
  return h("div", { class: "stack" },
    button(label, () => void connectRedirect(m).catch((e) => toast(messageOf(e))), "primary big"),
    button("Log in with a code", () => void loginWithCode(m).catch((e) => toast(messageOf(e))), "quiet"));
}

function installGuide(): HTMLElement {
  return h("div", { class: "guide" },
    h("h2", {}, "Add it to your Home Screen"),
    h("p", {}, "The app works once it is installed: Safari may delete what a website stores."),
    h("ol", { class: "steps" },
      h("li", {}, "Tap ", h("span", { class: "key" }, icon("share", 18), "Share"), " in Safari."),
      h("li", {}, "Choose ", h("strong", {}, "Add to Home Screen"), "."),
      h("li", {}, "Open Obsidian Manager from your Home Screen and connect Dropbox.")));
}

export function welcome(m: Model, error: string | null): Screen {
  const guide = isIos() && !isInstalled();
  const el = h("main", { class: "welcome" },
    h("div", { class: "welcome-top" }, brand(72), h("h1", {}, "Obsidian Manager"), h("p", { class: "lead" }, "Your Obsidian vaults on your phone. Read and edit your notes, also without a connection.")),
    error && banner("error", error),
    guide ? installGuide() : h("div", { class: "stack" },
      loginButtons(m, "Connect Dropbox"),
      h("button", { type: "button", id: "install", class: "quiet", hidden: !installPrompt, onclick: () => void installPrompt?.prompt() }, "Install the app")),
    h("p", { class: "muted small" }, "Your notes go straight from Dropbox to this phone. ", h("a", { href: `${REPO_URL}/blob/main/PRIVACY.md`, target: "_blank", rel: "noopener" }, "Privacy")),
    h("p", { class: "muted small" }, NOTICE));
  return { el };
}

export function loginAgain(m: Model): HTMLElement {
  return banner("error", "Dropbox no longer accepts this login. Your notes and changes are still on this phone.",
    button("Log in again", () => void connectRedirect(m).catch((e) => toast(messageOf(e))), "primary"),
    button("Use a code", () => void loginWithCode(m).catch((e) => toast(messageOf(e)))));
}

export function home(m: Model): Screen {
  const list = h("div", { class: "rows" });
  const top = h("div", {});
  const draw = async () => {
    const rows = await Promise.all(m.vaults.map(async (v) =>
      h("a", { class: "row vault-row", href: to.vault(v.id) }, icon("layers"),
        h("span", { class: "grow" }, h("span", { class: "row-title" }, v.name), statusLine(await vaultStatus(m, v))))));
    clear(top, m.state.needsLogin && loginAgain(m));
    clear(list, ...(rows.length ? rows : [h("div", { class: "empty" }, h("p", {}, "No vault on this phone yet."), h("a", { class: "button primary", href: to.add() }, "Add a vault"))]));
  };
  void draw();
  const redraw = soon(() => void draw());
  return {
    el: h("main", {},
      header({ title: "Your vaults", actions: [h("a", { class: "icon-button", href: to.settings(), "aria-label": "Settings" }, icon("settings"))] }),
      top, list,
      h("a", { class: "fab", href: to.add(), "aria-label": "Add a vault" }, icon("plus"), "Add a vault")),
    update: redraw,
  };
}

export function addVault(m: Model): Screen {
  const body = h("div", { class: "rows" }, spinner("Looking in Dropbox"));
  const el = h("main", {}, header({ title: "Add a vault", back: to.home() }),
    h("p", { class: "hint" }, "Vaults in ", h("strong", {}, m.folder || "your whole Dropbox"), ". ", h("a", { href: to.folder() }, "Choose another folder")),
    body);
  const add = async (v: { name: string; path: string }, row: HTMLButtonElement) => {
    row.disabled = true;
    row.classList.add("busy");
    try {
      const need = await m.measure(v);
      if (need.free !== null && need.bytes > need.free) {
        await sheet<void>("Not enough space", (close) => [
          h("p", {}, `${v.name} needs ${size(need.bytes)}, and this phone lets the app store ${size(Math.max(0, need.free!))} more. Free ${size(need.bytes - need.free!)} and try again.`),
          h("div", { class: "sheet-actions" }, button("Close", () => close(), "primary")),
        ]);
        return;
      }
      if (await confirmSheet(`Add ${v.name}`, [h("p", { class: "figure" }, `${count(need.files, "file")}, ${size(need.bytes)}`), "Everything is downloaded to this phone, notes first. The download runs while the app is open, and continues where it stopped."], "Add to this phone")) {
        const vault = await m.addVault(v);
        replace(to.vault(vault.id));
      }
    } catch (e) {
      toast(messageOf(e));
    } finally {
      row.disabled = false;
      row.classList.remove("busy");
    }
  };
  const load = async () => {
    clear(body, spinner("Looking in Dropbox"));
    try {
      const remote = await m.remoteVaults();
      const here = new Set(m.vaults.map((v) => v.path.toLowerCase()));
      if (remote === null || !remote.length) {
        clear(body, h("div", { class: "empty" },
          h("p", {}, remote === null ? `There is no folder ${m.folder} in your Dropbox.` : `There is no vault in ${m.folder || "your Dropbox"}. A vault is a folder that Obsidian has opened at least once.`),
          h("a", { class: "button primary", href: to.folder() }, "Choose another folder")));
        return;
      }
      clear(body, ...remote.map((v) => {
        const added = here.has(v.path.toLowerCase());
        const row: HTMLButtonElement = h("button", { type: "button", class: "row", disabled: added, onclick: () => void add(v, row) }, icon("layers"),
          h("span", { class: "grow row-title" }, v.name),
          h("span", { class: added ? "muted" : "link" }, added ? "On this phone" : "Add"));
        return row;
      }));
    } catch (e) {
      clear(body, isKind(e, "auth") ? loginAgain(m) : banner("error", messageOf(e), button("Try again", () => void load())));
    }
  };
  void load();
  return { el };
}

export function chooseFolder(m: Model): Screen {
  let path = "";
  const body = h("div", { class: "rows" });
  const here = h("p", { class: "hint" });
  const choose = button("", async () => {
    await m.setFolder(path);
    back(to.add());
  }, "primary big");
  const load = async (p: string) => {
    path = p;
    here.textContent = p || "Dropbox";
    choose.textContent = `Use ${p ? p.slice(p.lastIndexOf("/") + 1) : "the whole Dropbox"}`;
    clear(body, spinner("Reading folders"));
    try {
      const folders = await m.subfolders(p);
      if (path !== p) return;
      clear(body,
        p ? h("button", { type: "button", class: "row", onclick: () => void load(p.slice(0, p.lastIndexOf("/"))) }, icon("back"), h("span", { class: "grow row-title" }, "Up")) : null,
        ...folders.map((f) => h("button", { type: "button", class: "row", onclick: () => void load(f.path) }, icon("folder"), h("span", { class: "grow row-title" }, f.name))),
        !folders.length && h("p", { class: "empty" }, "No folders here."));
    } catch (e) {
      clear(body, banner("error", messageOf(e), button("Try again", () => void load(p))));
    }
  };
  void load("");
  return {
    el: h("main", {}, header({ title: "Vault folder", back: to.add() }),
      h("p", { class: "hint" }, "Choose the folder that contains your vaults. The app never touches anything outside it."),
      m.vaults.length > 0 && banner("info", "Vaults already on this phone must be inside the folder you choose, or they stop syncing."),
      here, body, h("div", { class: "bottom-action" }, choose)),
  };
}

export function settings(m: Model): Screen {
  const space = h("dd", {}, "…");
  void navigator.storage?.estimate?.().then((e) => (space.textContent = size(e.usage ?? 0))).catch(() => (space.textContent = "Unknown"));
  const login = m.login;
  const logout = async () => {
    const waiting = await m.waiting();
    const ok = await confirmSheet("Log out", [
      ...(waiting.length ? [banner("warn", `${count(waiting.length, "change")} not uploaded yet will be lost:`), h("ul", { class: "names" }, ...waiting.slice(0, 20).map((w) => h("li", {}, w)), waiting.length > 20 && h("li", {}, `and ${waiting.length - 20} more`))] : []),
      "This removes the login and all notes from this phone. Nothing changes in Dropbox.",
    ], waiting.length ? "Log out and lose the changes" : "Log out", true);
    if (!ok) return;
    await m.logout();
    go(to.home());
  };
  return {
    el: h("main", {}, header({ title: "Settings", back: to.home() }),
      h("dl", { class: "facts" },
        h("dt", {}, "Dropbox account"), h("dd", {}, login ? `${login.name} (${login.email})` : "Not connected"),
        h("dt", {}, "Vault folder"), h("dd", {}, m.folder || "The whole Dropbox", " ", h("a", { href: to.folder() }, "Change")),
        h("dt", {}, "Space used"), space,
        h("dt", {}, "Version"), h("dd", {}, __APP_VERSION__)),
      h("div", { class: "stack pad" }, button("Log out", () => void logout().catch((e) => toast(messageOf(e))), "danger-quiet")),
      h("p", { class: "muted small pad" }, `Obsidian Manager. ${NOTICE}. `, h("a", { href: REPO_URL, target: "_blank", rel: "noopener" }, "Source code"), ", ", h("a", { href: `${REPO_URL}/blob/main/PRIVACY.md`, target: "_blank", rel: "noopener" }, "privacy"), ".")),
  };
}

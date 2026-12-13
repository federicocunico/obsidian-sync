#!/usr/bin/env node
// README screenshots (project-docs spec): starts the Vite dev server, opens each screen in demo
// mode (fictional data, no backend) with headless Edge or Chrome, and writes docs/screenshots/.
// Browser: $OM_BROWSER, else Edge or Chrome at their standard paths.
import { execFile, execFileSync } from "node:child_process";
import { promisify } from "node:util";
import { existsSync, mkdirSync, mkdtempSync, rmSync, statSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { createServer } from "vite";

const root = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const outDir = join(root, "docs", "screenshots");

/** name, hash route, extra query, CSS size. */
export const SHOTS = [
  ["library-grid", "#/library", "theme=light", [1100, 720]],
  ["library-list", "#/library", "theme=light&layout=list", [1100, 720]],
  ["browser", "#/browser?account=dbx&path=Obsidian", "theme=light", [1100, 720]],
  ["vault", "#/vault?vault=thesis", "theme=light", [1100, 860]],
  ["delete", "#/vault?vault=archive", "theme=light&shot=delete", [1100, 760]],
  ["welcome", "#/welcome", "theme=light", [1100, 820]],
  ["library-dark", "#/library", "theme=dark", [1100, 720]],
  ["update-downloading", "#/library", "theme=light&update=downloading", [1100, 720]],
  ["update-ready", "#/settings", "theme=light&update=ready", [1100, 820]],
];

function candidates() {
  const env = process.env;
  if (process.platform === "win32") {
    const pf = [env["ProgramFiles(x86)"], env.ProgramFiles, env.LOCALAPPDATA].filter(Boolean);
    return [
      ...pf.map((p) => join(p, "Microsoft", "Edge", "Application", "msedge.exe")),
      ...pf.map((p) => join(p, "Google", "Chrome", "Application", "chrome.exe")),
    ];
  }
  if (process.platform === "darwin") {
    return ["/Applications/Google Chrome.app/Contents/MacOS/Google Chrome", "/Applications/Microsoft Edge.app/Contents/MacOS/Microsoft Edge"];
  }
  return ["/usr/bin/google-chrome", "/usr/bin/chromium", "/usr/bin/microsoft-edge"];
}

function findBrowser() {
  if (process.env.OM_BROWSER) {
    if (existsSync(process.env.OM_BROWSER)) return process.env.OM_BROWSER;
    throw new Error(`OM_BROWSER points to ${process.env.OM_BROWSER}, which does not exist.`);
  }
  const tried = candidates();
  const found = tried.find((p) => existsSync(p));
  if (found) return found;
  throw new Error(`No Edge or Chrome found. Looked in:\n  ${tried.join("\n  ")}\nSet OM_BROWSER to the path of a Chromium-based browser.`);
}

async function main() {
  const browser = findBrowser();
  let version = "?";
  try {
    // Edge/Chrome on Windows print no version on --version; read it from the file instead.
    version = process.platform === "win32"
      ? execFileSync("powershell", ["-NoProfile", "-Command", `(Get-Item '${browser}').VersionInfo.ProductVersion`], { encoding: "utf8" }).trim()
      : execFileSync(browser, ["--version"], { encoding: "utf8" }).trim();
  } catch { /* version is informational */ }
  console.log(`browser: ${browser} (${version})`);

  const server = await createServer({ root, logLevel: "error", server: { host: "127.0.0.1", port: 0, strictPort: false } });
  await server.listen();
  const port = server.httpServer.address().port;
  const profile = mkdtempSync(join(tmpdir(), "om-shots-"));
  mkdirSync(outDir, { recursive: true });
  const failed = [];
  try {
    for (const [name, hash, query, [w, h]] of SHOTS) {
      const file = join(outDir, `${name}.png`);
      rmSync(file, { force: true });
      const url = `http://127.0.0.1:${port}/?demo&${query}${hash}`;
      try {
        // Async: the dev server runs in this process and must keep answering the browser.
        await promisify(execFile)(browser, [
          "--headless=new", "--disable-gpu", "--hide-scrollbars", "--no-first-run", "--no-default-browser-check",
          `--user-data-dir=${profile}`, "--force-device-scale-factor=2", `--window-size=${w},${h}`,
          "--virtual-time-budget=5000", `--screenshot=${file}`, url,
        ], { timeout: 60_000, windowsHide: true });
        if (!existsSync(file)) throw new Error("no file written");
        console.log(`  ${name}.png  ${Math.round(statSync(file).size / 1024)} KB`);
      } catch (e) {
        failed.push(name);
        console.error(`  ${name}: ${e.message.split("\n")[0]}`);
      }
    }
  } finally {
    await server.close();
    rmSync(profile, { recursive: true, force: true });
  }
  if (failed.length) throw new Error(`screenshots failed: ${failed.join(", ")}`);
}

main().catch((e) => {
  console.error(e.message);
  process.exit(1);
});

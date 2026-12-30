// Build of the phone app into dist-mobile/: the app first, then its service worker, which needs the
// list of the built files.
import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import { cpSync, existsSync, readdirSync, readFileSync } from "node:fs";
import { join, relative, sep } from "node:path";
import { fileURLToPath } from "node:url";
import { build, defineConfig, type Plugin } from "vite";

const root = fileURLToPath(new URL(".", import.meta.url));
const outDir = fileURLToPath(new URL("../dist-mobile", import.meta.url));

/** Shown in Settings: the phone app has no version number of its own. */
function version(): string {
  const today = new Date().toISOString().slice(0, 10);
  try {
    const git = (...a: string[]) => execFileSync("git", a, { cwd: root, encoding: "utf8" }).trim();
    return `${today} (${git("rev-parse", "--short", "HEAD")}${git("status", "--porcelain") ? ", modified" : ""})`;
  } catch {
    return today;
  }
}

const pdfjs = fileURLToPath(new URL("../node_modules/pdfjs-dist", import.meta.url));
/** What pdf.js asks for while it reads some PDFs: fonts that are not embedded, Asian character maps,
 *  and decoders for scanned pages (the plain JavaScript ones: the page's rules forbid WebAssembly). */
const PDF_FILES: [folder: string, keep: RegExp][] = [["standard_fonts", /./], ["cmaps", /./], ["wasm", /nowasm|LICENSE/]];

function pdfFiles(): Plugin {
  return {
    name: "phone-pdf-files",
    configureServer(server) {
      server.middlewares.use("/pdf/", (req, res, next) => {
        const m = (req.url ?? "").match(/^\/(\w+)\/([\w.-]+)$/);
        const file = m && PDF_FILES.some(([f]) => f === m[1]) ? join(pdfjs, m[1], m[2]) : null;
        if (!file || !existsSync(file)) return next();
        if (file.endsWith(".js")) res.setHeader("Content-Type", "text/javascript");
        res.end(readFileSync(file));
      });
    },
    writeBundle() {
      for (const [folder, keep] of PDF_FILES) {
        for (const f of readdirSync(join(pdfjs, folder))) if (keep.test(f)) cpSync(join(pdfjs, folder, f), join(outDir, "pdf", folder, f));
      }
    },
  };
}

function serviceWorker(): Plugin {
  return {
    name: "phone-service-worker",
    apply: "build",
    async closeBundle() {
      if (!existsSync(outDir)) return;
      const files = readdirSync(outDir, { recursive: true, withFileTypes: true })
        .filter((f) => f.isFile() && f.name !== "sw.js")
        .map((f) => join(f.parentPath, f.name))
        .sort();
      const hash = createHash("sha256");
      for (const f of files) hash.update(relative(outDir, f)).update(readFileSync(f));
      await build({
        configFile: false,
        root,
        publicDir: false,
        logLevel: "warn",
        define: {
          // The 168 character maps are kept when a PDF asks for them, the rest at once.
          __PRECACHE__: JSON.stringify(files.map((f) => `/${relative(outDir, f).split(sep).join("/")}`).filter((f) => !/\/cmaps\/|LICENSE/.test(f))),
          __APP_VERSION__: JSON.stringify(hash.digest("hex").slice(0, 16)),
        },
        build: {
          target: "es2022",
          outDir,
          emptyOutDir: false,
          lib: { entry: join(root, "src/sw/sw.ts"), formats: ["iife"], name: "sw", fileName: () => "sw.js" },
        },
      });
    },
  };
}

export default defineConfig({
  root,
  clearScreen: false,
  define: { __APP_VERSION__: JSON.stringify(version()) },
  server: { port: 1421, strictPort: true, fs: { allow: [fileURLToPath(new URL("..", import.meta.url))] } },
  build: { target: ["es2022", "safari17"], outDir, emptyOutDir: true, chunkSizeWarningLimit: 1500 },
  plugins: [pdfFiles(), serviceWorker()],
});

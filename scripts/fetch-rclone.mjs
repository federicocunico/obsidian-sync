#!/usr/bin/env node
// Download the pinned rclone for a target triple, verify its SHA-256 against the official
// SHA256SUMS, and install it as src-tauri/binaries/rclone-<triple>[.exe] (design D15).
//
// Usage: node scripts/fetch-rclone.mjs [--target <triple>] [--sums-file <path>] [--force]
//   --target     defaults to the host triple reported by `rustc -vV`
//   --sums-file  use a local SHA256SUMS instead of downloading it (used by tests)

import { createHash } from "node:crypto";
import { execFileSync } from "node:child_process";
import { chmodSync, existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const ROOT = resolve(dirname(fileURLToPath(import.meta.url)), "..");

export const TARGETS = {
  "aarch64-apple-darwin": "osx-arm64",
  "x86_64-apple-darwin": "osx-amd64",
  "x86_64-pc-windows-msvc": "windows-amd64",
  // Dev/test only (cloud and Linux dev environments). Never a release target.
  "x86_64-unknown-linux-gnu": "linux-amd64",
};

function parseArgs(argv) {
  const out = { force: false };
  for (let i = 0; i < argv.length; i++) {
    const a = argv[i];
    if (a === "--target") out.target = argv[++i];
    else if (a === "--sums-file") out.sumsFile = argv[++i];
    else if (a === "--force") out.force = true;
    else throw new Error(`Unknown argument: ${a}`);
  }
  return out;
}

function hostTriple() {
  const out = execFileSync("rustc", ["-vV"], { encoding: "utf8" });
  const m = out.match(/^host:\s*(\S+)/m);
  if (!m) throw new Error("Could not determine host triple from `rustc -vV`");
  return m[1];
}

async function download(url) {
  const res = await fetch(url);
  if (!res.ok) throw new Error(`GET ${url} failed: HTTP ${res.status}`);
  return Buffer.from(await res.arrayBuffer());
}

export function expectedHash(sumsText, fileName) {
  for (const line of sumsText.split(/\r?\n/)) {
    const m = line.match(/^([0-9a-f]{64})\s+\*?(\S+)$/i);
    if (m && m[2] === fileName) return m[1].toLowerCase();
  }
  return null;
}

function extract(zipPath, destDir) {
  if (process.platform === "win32") {
    execFileSync("powershell", ["-NoProfile", "-Command",
      `Expand-Archive -LiteralPath '${zipPath}' -DestinationPath '${destDir}' -Force`], { stdio: "inherit" });
  } else {
    execFileSync("unzip", ["-q", "-o", zipPath, "-d", destDir], { stdio: "inherit" });
  }
}

async function main() {
  const args = parseArgs(process.argv.slice(2));
  const target = args.target ?? hostTriple();
  const asset = TARGETS[target];
  if (!asset) throw new Error(`Unsupported target ${target}. Supported: ${Object.keys(TARGETS).join(", ")}`);

  const version = readFileSync(join(ROOT, "rclone.version"), "utf8").trim().replace(/^v/, "");
  const exe = target.includes("windows") ? ".exe" : "";
  const dest = join(ROOT, "src-tauri", "binaries", `rclone-${target}${exe}`);
  if (existsSync(dest) && !args.force) {
    const have = execFileSync(dest, ["version"], { encoding: "utf8" }).split("\n")[0];
    if (have.includes(`v${version}`)) {
      console.log(`${dest} already at ${have}`);
      return;
    }
  }

  const name = `rclone-v${version}-${asset}`;
  const base = `https://downloads.rclone.org/v${version}`;
  console.log(`Fetching ${name}.zip for ${target}`);
  const sums = args.sumsFile ? readFileSync(args.sumsFile, "utf8") : (await download(`${base}/SHA256SUMS`)).toString("utf8");
  const want = expectedHash(sums, `${name}.zip`);
  if (!want) throw new Error(`${name}.zip not listed in SHA256SUMS`);

  const zip = await download(`${base}/${name}.zip`);
  const got = createHash("sha256").update(zip).digest("hex");
  if (got !== want) {
    throw new Error(`Checksum mismatch for ${name}.zip: expected ${want}, got ${got}`);
  }
  console.log(`SHA-256 verified: ${got}`);

  const work = mkdtempSync(join(tmpdir(), "fetch-rclone-"));
  try {
    const zipPath = join(work, `${name}.zip`);
    writeFileSync(zipPath, zip);
    extract(zipPath, work);
    const bin = readFileSync(join(work, name, `rclone${exe}`));
    mkdirSync(dirname(dest), { recursive: true });
    writeFileSync(dest, bin);
    if (!exe) chmodSync(dest, 0o755);
  } finally {
    rmSync(work, { recursive: true, force: true });
  }
  console.log(`Installed ${dest}`);
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  main().catch((e) => {
    console.error(`fetch-rclone: ${e.message}`);
    process.exit(1);
  });
}

#!/usr/bin/env node
// Write a version into the three manifests (package.json, src-tauri/tauri.conf.json,
// src-tauri/Cargo.toml). The release workflow runs it with the pushed tag, so any tag
// `vX.Y.Z` builds that version without editing the files first.
//
//   node scripts/stamp-version.mjs v0.3.0      (or 0.3.0)
//
// Only X.Y.Z or X.Y.Z-N (numeric pre-release, published as a pre-release) are accepted: the
// Windows MSI installer cannot carry other pre-release labels.
import { readFileSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

export const VERSION_RE = /^\d+\.\d+\.\d+(-\d+)?$/;

export function parseTag(tag) {
  const v = String(tag ?? "").trim().replace(/^v/, "");
  if (!VERSION_RE.test(v)) {
    throw new Error(`Tag "${tag}" is not vX.Y.Z or vX.Y.Z-N (e.g. v0.3.0 or v0.3.0-1)`);
  }
  return v;
}

export function stampJson(text, version) {
  const j = JSON.parse(text);
  j.version = version;
  return JSON.stringify(j, null, 2) + "\n";
}

/** Replace the `version` of the `[package]` table only. */
export function stampCargo(text, version) {
  const lines = text.split("\n");
  let inPackage = false;
  let done = false;
  for (let i = 0; i < lines.length; i++) {
    const t = lines[i].trim();
    if (t.startsWith("[")) inPackage = t === "[package]";
    else if (inPackage && !done && /^version\s*=/.test(t)) {
      lines[i] = `version = "${version}"`;
      done = true;
    }
  }
  if (!done) throw new Error("No version in the [package] table of Cargo.toml");
  return lines.join("\n");
}

function main() {
  const version = parseTag(process.argv[2]);
  const root = join(dirname(fileURLToPath(import.meta.url)), "..");
  for (const f of ["package.json", "src-tauri/tauri.conf.json"]) {
    const p = join(root, f);
    writeFileSync(p, stampJson(readFileSync(p, "utf8"), version));
  }
  const cargo = join(root, "src-tauri/Cargo.toml");
  writeFileSync(cargo, stampCargo(readFileSync(cargo, "utf8"), version));
  console.log(`version ${version} written to package.json, tauri.conf.json and Cargo.toml`);
}

if (process.argv[1] && fileURLToPath(import.meta.url) === process.argv[1]) main();

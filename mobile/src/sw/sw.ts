/// <reference lib="webworker" />
// Service worker (design D8): the app's own files for offline use, and vault files for images, audio
// and video. Built separately by mobile/vite.config.ts, which provides the file list and the version.
import { CHUNK } from "../config";
import { Db, type ChunkRec } from "../store/db";
import { mayRead, parseVaultUrl, vaultResponse } from "./vaultfile";

const sw = self as unknown as ServiceWorkerGlobalScope;
const CACHE = `app-${__APP_VERSION__}`;

sw.addEventListener("install", (e) => {
  e.waitUntil(caches.open(CACHE).then((c) => c.addAll(__PRECACHE__.map((u) => new Request(u, { cache: "reload" })))));
});

sw.addEventListener("activate", (e) => {
  e.waitUntil((async () => {
    for (const k of await caches.keys()) if (k !== CACHE) await caches.delete(k);
    await sw.clients.claim();
  })());
});

sw.addEventListener("message", (e) => {
  if (e.data === "activate") void sw.skipWaiting();
});

let db: Promise<Db> | null = null;
const database = (): Promise<Db> => (db ??= Db.open().catch((e) => ((db = null), Promise.reject(e))));

async function vaultFile(req: Request): Promise<Response> {
  const f = parseVaultUrl(req.url);
  if (!f || !mayRead(req)) return new Response("Not available", { status: 403, headers: { "Content-Type": "text/plain" } });
  const piece = async (d: Db, i: number) => (await d.get<ChunkRec>("chunks", [f.vault, f.hash, i]))?.data ?? null;
  const answer = async () => {
    const d = await database();
    return vaultResponse(f, req.headers.get("Range"), (_, i) => piece(d, i), CHUNK);
  };
  try {
    return await answer();
  } catch {
    db = null; // The connection was closed by the browser: open it again.
    return answer();
  }
}

sw.addEventListener("fetch", (e) => {
  const url = new URL(e.request.url);
  if (url.origin !== sw.location.origin) return; // Dropbox and remote images go straight out.
  if (url.pathname.startsWith("/_vault/")) return e.respondWith(vaultFile(e.request));
  if (e.request.method !== "GET") return;
  e.respondWith((async () => {
    const cache = await caches.open(CACHE);
    const hit = await cache.match(e.request.mode === "navigate" ? "/index.html" : e.request, { ignoreSearch: true });
    if (hit) return hit;
    const res = await fetch(e.request);
    if (res.ok && url.pathname.startsWith("/pdf/")) void cache.put(e.request, res.clone());
    return res;
  })());
});

// What the app does with each type of file. Also used by the service worker.
import { extension } from "./names";

const MIME: Record<string, string> = {
  png: "image/png", jpg: "image/jpeg", jpeg: "image/jpeg", gif: "image/gif", webp: "image/webp", avif: "image/avif", bmp: "image/bmp", svg: "image/svg+xml", heic: "image/heic",
  mp3: "audio/mpeg", m4a: "audio/mp4", wav: "audio/wav", ogg: "audio/ogg", oga: "audio/ogg", flac: "audio/flac", "3gp": "audio/3gpp",
  mp4: "video/mp4", m4v: "video/mp4", mov: "video/quicktime", webm: "video/webm", ogv: "video/ogg", mkv: "video/x-matroska",
  pdf: "application/pdf",
};

export const mimeOf = (path: string): string => MIME[extension(path)] ?? "application/octet-stream";

export type Media = "image" | "audio" | "video" | "pdf" | "other";

export function mediaOf(path: string): Media {
  const m = mimeOf(path);
  const kind = m.slice(0, m.indexOf("/"));
  return kind === "image" || kind === "audio" || kind === "video" ? kind : m === "application/pdf" ? "pdf" : "other";
}

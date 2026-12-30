declare module "markdown-it-footnote" {
  import type { MarkdownIt } from "markdown-it";
  export default function footnote(md: MarkdownIt): void;
}

declare module "pdfjs-dist/legacy/build/pdf.min.mjs" {
  export * from "pdfjs-dist";
}

/** Set by mobile/vite.config.ts. */
declare const __APP_VERSION__: string;
/** The built files to store for offline use (service worker only). */
declare const __PRECACHE__: string[];

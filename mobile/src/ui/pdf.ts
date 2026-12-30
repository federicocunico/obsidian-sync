// PDF viewer: draws the pages near the visible part only, to stay within a phone's memory.
import { getDocument, GlobalWorkerOptions, type PDFDocumentProxy } from "pdfjs-dist/legacy/build/pdf.min.mjs";
import workerUrl from "pdfjs-dist/legacy/build/pdf.worker.min.mjs?url";
import { banner, clear, h, spinner } from "./kit";

GlobalWorkerOptions.workerSrc = workerUrl;

/** Show a PDF in `el`; returns the function that closes it. */
export function showPdf(el: HTMLElement, url: string): () => void {
  clear(el, spinner("Opening the PDF"));
  const task = getDocument({
    url,
    cMapUrl: `${location.origin}/pdf/cmaps/`,
    standardFontDataUrl: `${location.origin}/pdf/standard_fonts/`,
    wasmUrl: `${location.origin}/pdf/wasm/`,
    useWasm: false,
  });
  let observer: IntersectionObserver | null = null;
  const draw = async (pdf: PDFDocumentProxy) => {
    const first = await pdf.getPage(1);
    const { width, height } = first.getViewport({ scale: 1 });
    const pages = Array.from({ length: pdf.numPages }, (_, i) => h("div", { class: "pdf-page", "data-page": String(i + 1), style: `aspect-ratio:${width}/${height}`, role: "img", "aria-label": `Page ${i + 1} of ${pdf.numPages}` }));
    clear(el, ...pages);
    observer = new IntersectionObserver((entries) => {
      for (const e of entries) void show(pdf, e.target as HTMLElement, e.isIntersecting);
    }, { rootMargin: "100% 0px" });
    for (const p of pages) observer.observe(p);
  };
  const show = async (pdf: PDFDocumentProxy, box: HTMLElement, visible: boolean) => {
    if (!visible) {
      box.replaceChildren();
      delete box.dataset.drawn;
      return;
    }
    if (box.dataset.drawn) return;
    box.dataset.drawn = "1";
    const page = await pdf.getPage(Number(box.dataset.page));
    const base = page.getViewport({ scale: 1 });
    box.style.aspectRatio = `${base.width}/${base.height}`;
    const viewport = page.getViewport({ scale: (box.clientWidth / base.width) * Math.min(devicePixelRatio || 1, 3) });
    const canvas = h("canvas", { width: Math.floor(viewport.width), height: Math.floor(viewport.height) });
    await page.render({ canvas, viewport }).promise;
    if (box.dataset.drawn) box.replaceChildren(canvas);
  };
  task.promise.then(draw).catch((e: Error) => clear(el, banner("error", e.name === "PasswordException" ? "This PDF needs a password. Share it to open it in another app." : "This PDF cannot be shown. Share it to open it in another app.")));
  return () => {
    observer?.disconnect();
    void task.destroy();
  };
}

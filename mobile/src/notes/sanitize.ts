// The only way HTML from a note reaches the page (design D9).
import DOMPurify from "dompurify";

const FORBIDDEN = [
  "style", "form", "input", "textarea", "select", "option", "button", "iframe", "frame", "object", "embed",
  "link", "meta", "base", "svg", "math", "template", "slot", "dialog", "audio", "video", "source", "track", "picture", "area", "map",
];

let ready = false;

function prepare(): void {
  if (ready) return;
  ready = true;
  DOMPurify.addHook("afterSanitizeAttributes", (el) => {
    if (el.tagName === "IMG") {
      const src = el.getAttribute("src") ?? "";
      if (!/^(https?:|data:image\/)/i.test(src)) {
        // `<img src="photo.png">` in a note is a file of the vault.
        el.removeAttribute("src");
        if (src && !/^[a-z][a-z0-9+.-]*:|^\/\//i.test(src)) el.setAttribute("data-embed", src);
      }
      el.setAttribute("referrerpolicy", "no-referrer");
    }
    if (el.tagName === "A" && /^(https?:|mailto:|tel:)/i.test(el.getAttribute("href") ?? "")) {
      el.setAttribute("target", "_blank");
      el.setAttribute("rel", "noopener noreferrer");
    }
  });
}

export function sanitize(html: string): DocumentFragment {
  prepare();
  const out = DOMPurify.sanitize(html, {
    RETURN_DOM_FRAGMENT: true,
    FORBID_TAGS: FORBIDDEN,
    FORBID_ATTR: ["style", "srcset", "action", "formaction", "background", "poster", "ping", "contenteditable", "autofocus"],
    ALLOWED_URI_REGEXP: /^(?:(?:https?|mailto|tel):|data:image\/(?:png|jpe?g|gif|webp);|[^a-z]|[a-z+.-]+(?:[^a-z+.\-:]|$))/i,
    SANITIZE_NAMED_PROPS: true,
  });
  return out ?? document.createDocumentFragment();
}

import DOMPurify from "dompurify";
import { md } from "./markdownParser";

DOMPurify.addHook("afterSanitizeAttributes", (node) => {
  if (node.tagName === "A") {
    node.setAttribute("rel", "noopener noreferrer nofollow");
    node.setAttribute("target", "_blank");
  }
});

/** All Markdown, including highlighted code, passes through this final sanitizer. */
export function renderMarkdown(src: string, codeButtons = false): string {
  return DOMPurify.sanitize(md.render(src, { codeButtons }), { USE_PROFILES: { html: true } });
}

import MarkdownIt from "markdown-it";
import DOMPurify from "dompurify";
import hljs from "highlight.js/lib/core";
import bash from "highlight.js/lib/languages/bash";
import css from "highlight.js/lib/languages/css";
import javascript from "highlight.js/lib/languages/javascript";
import json from "highlight.js/lib/languages/json";
import python from "highlight.js/lib/languages/python";
import rust from "highlight.js/lib/languages/rust";
import sql from "highlight.js/lib/languages/sql";
import typescript from "highlight.js/lib/languages/typescript";
import xml from "highlight.js/lib/languages/xml";

const languages = { bash, css, javascript, json, python, rust, sql, typescript, xml };
for (const [name, language] of Object.entries(languages)) hljs.registerLanguage(name, language);

const md = new MarkdownIt({
  html: false,
  linkify: true,
  highlight(code, lang) {
    // Leave unknown and large blocks to markdown-it's plain text escaping.
    if (!lang || !hljs.getLanguage(lang) || code.length > 32_768) return "";
    return hljs.highlight(code, { language: lang, ignoreIllegals: true }).value;
  },
});
md.validateLink = (url) => /^https?:\/\//i.test(url);
// Never contact a server just by rendering or replaying an answer.
md.renderer.rules.image = (tokens, i) => md.utils.escapeHtml(tokens[i].content);
const renderFence = md.renderer.rules.fence!;
md.renderer.rules.fence = (tokens, i, options, env, renderer) => {
  const block = renderFence(tokens, i, options, env, renderer);
  if (!env.codeButtons) return block;
  const language = md.utils.escapeHtml(tokens[i].info.trim().split(/\s+/)[0]);
  return `<div class="code-block"><div><span>${language}</span><button type="button">Copy code</button></div>${block}</div>`;
};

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

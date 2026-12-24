// Markdown, code and SVG need no JavaScript VM. Parse into the same limited
// display protocol without ever putting the input in a webview document.
import { SaxesParser } from "saxes";
import { md, highlightCode } from "../utils/markdownParser";
import { maxDisplay, maxSource } from "./protocol";

type Element = [string, number, [string, string][], (string | Element)[]];
export type StaticFormat = "markdown" | "code" | "svg";

export function markup(format: StaticFormat, source: string) {
  if (source.length > maxSource) throw "size";
  if (format === "markdown")
    source = "<body>" + md.set({ xhtmlOut: true }).render(source) + "</body>";
  if (format === "code")
    source = "<body><pre><code>" + highlightCode(source) + "</code></pre></body>";
  if (source.length > maxDisplay) throw "size";
  const root: Element = ["body", 0, [], []];
  const stack = [root];
  const parser = new SaxesParser();
  let next = 1;
  parser.on("doctype", () => {
    throw "syntax";
  });
  parser.on("opentag", ({ name, attributes }) => {
    if (stack.length === 1 && name !== (format === "svg" ? "svg" : "body")) throw "syntax";
    if (stack.length > 48 || next > 1200) throw "size";
    const node: Element = [name, next++, Object.entries(attributes), []];
    stack[stack.length - 1][3].push(node);
    stack.push(node);
  });
  const text = (value: string) => stack[stack.length - 1][3].push(value);
  parser.on("text", text);
  parser.on("cdata", text);
  parser.on("closetag", () => stack.pop());
  try {
    parser.write(source).close();
  } catch (e) {
    throw e === "size" ? "size" : "syntax";
  }
  const tree = JSON.stringify(root);
  if (tree.length > maxDisplay) throw "size";
  return tree;
}

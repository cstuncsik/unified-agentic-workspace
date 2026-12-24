import { maxDisplay } from "./protocol";

// This is the trust boundary. Build a fresh tree from inert primitives, never
// insert guest HTML, bind guest props, or let the webview parse guest CSS.
const html = new Set(
  "div section header footer main article aside h1 h2 h3 h4 h5 h6 p blockquote pre code span small em strong b i s del mark sub sup br hr ul ol li dl dt dd button table thead tbody tfoot tr th td figure figcaption time".split(
    " ",
  ),
);
const shapes = new Set(
  "svg g rect path circle ellipse line polyline polygon text tspan title".split(" "),
);
const numbers = new Set(
  "x x1 x2 y y1 y2 cx cy r rx ry dx dy width height opacity stroke-width font-size font-weight stroke-opacity fill-opacity".split(
    " ",
  ),
);
const layout = new Set(
  "display flex flex-direction flex-wrap flex-grow flex-shrink justify-content align-items gap row-gap column-gap padding padding-inline padding-block padding-top padding-bottom padding-left padding-right margin margin-inline margin-block margin-top margin-bottom margin-left margin-right width max-width min-width height max-height min-height border border-top border-bottom border-left border-right border-color border-radius font-size font-style font-weight line-height letter-spacing text-align text-transform text-decoration opacity white-space".split(
    " ",
  ),
);
const palette = new Map(
  Object.entries({
    "--_text": "#24273c",
    "--_text-sec": "#535877",
    "--_text-muted": "#757d9b",
    "--_line": "#777caf",
    "--_arrow": "#5357ae",
    "--_node-fill": "#f1f2ff",
    "--_node-stroke": "#898ce1",
    "--_group-fill": "#f9faff",
  }),
);

function color(value: string) {
  if (/^(?:#[a-f\d]{3,8}|[a-z]+|(?:rgb|hsl)a?\([\d.,% /-]{1,48}\))$/i.test(value)) return value;
  return palette.get(/^var\((--_[\w-]+)\)$/.exec(value)?.[1] ?? "");
}
function bounded(value: string, max = 4096) {
  return !/\d[eE]/.test(value) && (value.match(/[\d.]+/g) ?? []).every((n) => Number(n) <= max);
}

function applyStyle(node: HTMLElement | SVGElement, value: string, depth: number) {
  for (const item of value.split(";").slice(0, 48)) {
    const pair = item.split(":");
    if (pair.length !== 2) continue;
    const [key, raw] = pair.map((s) => s.trim().toLowerCase());
    if (["color", "background", "background-color", "fill", "stroke"].includes(key)) {
      const safe = color(raw);
      if (safe) node.style.setProperty(key === "background" ? "background-color" : key, safe);
    } else if (
      layout.has(key) &&
      /^[a-z0-9 .%#-]{1,56}$/.test(raw) &&
      bounded(raw, key === "font-size" ? 96 : 1200)
    ) {
      if (
        key === "display" &&
        (depth > 6 || !/^(block|inline|inline-block|flex|inline-flex|none)$/.test(raw))
      )
        continue;
      if (key === "font-size" && !/^(?:[\d.]+px|[0-4](?:\.\d+)?rem)$/.test(raw)) continue;
      if (/\d(?:em|vh|vw|in|pc|pt|cm|mm|ch|ex|vmin|vmax|cap|lh)/.test(raw)) continue;
      node.style.setProperty(key, raw);
    }
  }
}
function geometry(el: SVGElement, key: string, value: string) {
  if (
    !bounded(value, key === "font-size" || key === "stroke-width" ? 96 : 8192) &&
    key !== "fill" &&
    key !== "stroke"
  )
    return;
  if (key === "fill" || key === "stroke") {
    const safe = color(value);
    if (safe) el.setAttribute(key, safe);
  } else if (key === "viewbox" && /^[\d. ,+-]{1,72}$/.test(value)) {
    const fields = value.trim().split(/[ ,]+/).map(Number);
    if (fields.length === 4 && fields[2] >= 1 && fields[3] >= 1) el.setAttribute("viewBox", value);
  } else if (numbers.has(key) && /^[\d. ,%+-]{1,48}$/.test(value)) {
    el.setAttribute(key, value);
  } else if (
    (key === "d" || key === "points") &&
    /^[\d\s.,+MaAcCsSqQtTlLHVhvzZm-]{1,8192}$/.test(value)
  ) {
    el.setAttribute(key, value);
  } else if (
    ["stroke-linecap", "stroke-linejoin", "text-anchor"].includes(key) &&
    /^[a-z]+$/.test(value)
  ) {
    el.setAttribute(key, value);
  }
}

export function displayTree(json: string) {
  if (typeof json !== "string" || json.length > maxDisplay) throw "size";
  let budget = 3000;
  const targets = new WeakMap<Node, number>();
  function build(item: unknown, svg: boolean, depth: number): Node {
    if (--budget < 0 || depth > 48) throw "size";
    if (typeof item === "string") return document.createTextNode(item);
    if (!Array.isArray(item) || item.length !== 4) throw "display";
    let [tag, id, attrs, children] = item;
    if (
      typeof tag !== "string" ||
      !Number.isSafeInteger(id) ||
      id < 0 ||
      id > 1200 ||
      !Array.isArray(attrs) ||
      attrs.length > 80 ||
      !Array.isArray(children)
    )
      throw "display";
    tag = tag.toLowerCase();
    if (tag === "svg") {
      if (svg) throw "display";
      svg = true;
    }
    if (tag === "body" || tag === "html") tag = "div";
    if (tag === "table" && depth > 6) throw "size";
    if (tag === "a") tag = "span";
    if (!(svg ? shapes : html).has(tag)) return document.createTextNode("");
    const el = svg
      ? document.createElementNS("http://www.w3.org/2000/svg", tag)
      : document.createElement(tag);
    targets.set(el, id);
    if (el instanceof HTMLButtonElement) el.type = "button";
    for (const attr of attrs) {
      if (
        !Array.isArray(attr) ||
        attr.length !== 2 ||
        typeof attr[0] !== "string" ||
        typeof attr[1] !== "string"
      )
        throw "display";
      const key = attr[0].toLowerCase();
      const value = attr[1];
      if (key === "style") applyStyle(el, value, depth);
      else if (tag === "span" && key === "class" && /^hljs-[a-z-]{1,30}$/.test(value))
        el.setAttribute("class", value);
      else if (key === "aria-label") el.setAttribute(key, value.slice(0, 120));
      else if (el instanceof SVGElement) geometry(el, key, value);
      else if (key === "disabled" && el instanceof HTMLButtonElement) el.disabled = true;
    }
    for (const c of children) el.appendChild(build(c, svg, depth + 1));
    return el;
  }
  const root = build(JSON.parse(json), false, 0);
  if (!(root instanceof HTMLElement) || (!root.textContent?.trim() && !root.querySelector("svg *")))
    throw "display";
  return { root, targets };
}

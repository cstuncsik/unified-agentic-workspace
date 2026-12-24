import "./intrinsics";
// Runs entirely *inside QuickJS*. This DOM has no browser, URL loader, IPC or
// system bindings. Assume everything it returns, including IDs, is forged.
import { parseHTML } from "linkedom/worker";
import React from "react";

const { window, document } = parseHTML("<html><head></head><body></body></html>");
Object.assign(globalThis, {
  window,
  document,
  React,
  self: window,
  Event: window.Event,
});
const ReactDOM = require("react-dom");
globalThis.ReactDOM = ReactDOM;

let targets = [];
function snapshot() {
  targets = [];
  function visit(node, depth) {
    if (depth > 48 || targets.length > 1200) throw Error("size");
    if (node.nodeType === 3) return node.data;
    if (node.nodeType !== 1 || /^(script|style|link|meta)$/i.test(node.localName)) return "";
    const id = targets.push(node) - 1;
    const attrs = Array.from(node.attributes, (a) => [a.name, a.value]);
    return [node.localName, id, attrs, Array.from(node.childNodes, (n) => visit(n, depth + 1))];
  }
  return JSON.stringify(visit(document.body, 0));
}

globalThis.start = (format, source) => {
  if (format === "react") {
    const exports = {};
    const load = (name) => {
      if (name === "react") return React;
      if (name === "react-dom") return ReactDOM;
      throw Error("import");
    };
    const App = Function(
      "React",
      "require",
      "exports",
      source + "\n;return exports.default || (typeof App !== 'undefined' ? App : null);",
    )(React, load, exports);
    if (!App) throw Error("component");
    ReactDOM.render(React.createElement(App), document.body);
  } else {
    document.body.innerHTML = source;
    if (format === "html") {
      for (const script of document.querySelectorAll("script")) {
        if (script.hasAttribute("src") || script.type === "module") throw Error("import");
        (0, eval)(script.textContent);
      }
      for (const el of document.querySelectorAll("[onclick]")) {
        el.addEventListener("click", Function("event", el.getAttribute("onclick")));
      }
      // Resolve simple local rules here. Never forward a stylesheet to the app.
      for (const sheet of document.querySelectorAll("style")) {
        for (const [, selector, rule] of sheet.textContent.matchAll(/([^{}]+)\{([^{}]+)\}/g)) {
          if (!/^[\w.#, -]+$/.test(selector.trim())) continue;
          for (const el of document.querySelectorAll(selector.trim())) {
            el.setAttribute("style", rule + ";" + (el.getAttribute("style") || ""));
          }
        }
      }
    }
  }
  if (format === "mermaid") {
    // Preserve flow direction without passing any marker URL or ID through
    // to the real DOM. Use the last segment of a line or polyline.
    for (const edge of document.querySelectorAll("polyline, line")) {
      const attr = (key) => Number(edge.getAttribute(key));
      const coords = edge.hasAttribute("points")
        ? edge.getAttribute("points").trim().split(/[ ,]+/).map(Number)
        : ["x1", "y1", "x2", "y2"].map(attr);
      for (const side of ["start", "end"]) {
        if (!edge.hasAttribute("marker-" + side)) continue;
        let [x, y, a, b] = coords;
        if (side === "end") [a, b, x, y] = coords.slice(-4);
        const distance = Math.hypot(x - a, y - b);
        if (!distance) continue;
        const dx = (x - a) / distance,
          dy = (y - b) / distance;
        const arrow = document.createElement("polygon");
        arrow.setAttribute("fill", "#6366a5");
        arrow.setAttribute(
          "points",
          [
            x,
            y,
            x - 8 * dx + 3 * dy,
            y - 8 * dy - 3 * dx,
            x - 8 * dx - 3 * dy,
            y - 8 * dy + 3 * dx,
          ].join(" "),
        );
        edge.parentNode.appendChild(arrow);
      }
    }
  }
  return snapshot();
};
globalThis.activate = (id) => {
  const target = targets[id];
  if (!target) throw Error();
  target.dispatchEvent(new window.Event("click", { bubbles: true, cancelable: true }));
  return snapshot();
};

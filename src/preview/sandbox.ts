import variant from "@jitl/quickjs-singlefile-browser-release-sync";
import { newQuickJSWASMModuleFromVariant } from "quickjs-emscripten-core";
import { transform } from "sucrase";
import { SaxesParser } from "saxes";
import type { Format } from "../types/artifact";
import { md, highlightCode } from "../utils/markdownParser";
import guest from "./guest.js?raw";
import mermaid from "./mermaid.js?raw";

import { maxSource, maxDisplay } from "./protocol";

function compile(source: string) {
  if (/\bimport\s*\(/.test(source)) throw "import";
  try {
    return transform(source, {
      transforms: ["jsx", "typescript", "imports"],
      production: true,
      keepUnusedImports: true,
    }).code;
  } catch {
    throw "syntax";
  }
}

function checkSvg(source: string) {
  const parser = new SaxesParser();
  let root = "";
  parser.on("opentag", (tag) => (root ||= tag.name));
  parser.on("doctype", () => {
    throw "syntax";
  });
  try {
    parser.write(source).close();
    if (root !== "svg") throw "syntax";
  } catch {
    throw "syntax";
  }
}

// One interpreter, document and event table per worker. No module loader,
// native callbacks, Promise pump or filesystem. Drop the whole worker on exit.
export async function sandbox(format: Format, source: string) {
  if (source.length > maxSource) throw "size";
  if (format === "react") source = compile(source);
  if (format === "svg") checkSvg(source);
  if (format === "markdown") source = md.render(source);
  if (format === "code") source = "<pre><code>" + highlightCode(source) + "</code></pre>";
  if (format === "mermaid") {
    if (source.length > 8192 || source.split(/[\n;]/).length > 100 || source.split("&").length > 32)
      throw "size";
    if (
      !/^\s*(?:graph|flowchart|sequenceDiagram|classDiagram|stateDiagram(?:-v2)?|erDiagram)\b/.test(
        source,
      )
    )
      throw "diagram";
  }
  if (source.length > maxDisplay) throw "size";

  const wasm = await newQuickJSWASMModuleFromVariant(variant);
  const vm = wasm.newContext();
  vm.runtime.setMemoryLimit(24 * 1024 * 1024);
  vm.runtime.setMaxStackSize(512 * 1024);
  let deadline = 0;
  vm.runtime.setInterruptHandler(() => performance.now() > deadline);
  function evaluate(script: string) {
    deadline = performance.now() + 2500;
    const result = vm.evalCode(script, "preview.js", { type: "global" });
    if (result.error) {
      // Never dump guest-controlled exception objects, source or stack traces.
      const reason = vm.getString(result.error);
      result.dispose();
      if (performance.now() >= deadline) throw "timeout";
      if (reason.startsWith("SyntaxError:")) throw "syntax";
      for (const kind of ["import", "component", "size"])
        if (reason === "Error: " + kind) throw kind;
      throw "runtime";
    }
    const json = result.value.consume((value) => vm.getString(value));
    if (json.length > maxDisplay) throw "size";
    return json;
  }
  try {
    if (format === "mermaid") {
      evaluate(mermaid + "\n;''");
      source = evaluate("diagram(" + JSON.stringify(source) + ")");
    }
    evaluate(guest + "\n;''");
  } catch (error) {
    vm.dispose();
    if (format === "mermaid" && error === "runtime") throw "diagram";
    throw error;
  }
  return {
    render: () => evaluate("start(" + JSON.stringify(format) + "," + JSON.stringify(source) + ")"),
    click: (id: number) => {
      if (!Number.isSafeInteger(id) || id < 0 || id > 1200) throw "display";
      return evaluate("activate(" + id + ")");
    },
    dispose: () => vm.dispose(),
  };
}

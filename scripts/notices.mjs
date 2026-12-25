// Run from the repository root after a frozen install and cargo fetch --locked.
// Read source manifests and build graphs locally. Never fetch a moving license at build time.
import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import { existsSync, readFileSync, readdirSync, realpathSync, writeFileSync } from "node:fs";
import { createRequire } from "node:module";
import { dirname, join, resolve } from "node:path";
import { build } from "vite";
import { appConfig } from "../vite.config.ts";

const file = "THIRD_PARTY_NOTICES.txt";
const text = (path) => readFileSync(path, "utf8");
const json = (path) => JSON.parse(text(path));
const digest = (bytes) => createHash("sha256").update(bytes).digest("hex");
const supplemental = (name) => text(`scripts/notice-sources/${name}.txt`);
const mit = text("LICENSE").match(/Permission is hereby granted,[\s\S]+/)[0];
const texts = new Map();
const entries = new Map();

function reference(body) {
  const clean = body.replaceAll("\r", "").replaceAll("\t", "    ").replace(/ +$/gm, "").trim();
  if (!clean || clean.includes("\uFFFD")) throw new Error("Empty or invalid notice");
  const ref = digest(clean).slice(0, 12);
  if (texts.has(ref) && texts.get(ref) !== clean) throw new Error("Notice ID collision");
  texts.set(ref, clean);
  return ref;
}

function packageNotices(directory, id) {
  const bodies = readdirSync(directory, { withFileTypes: true })
    .filter(
      (entry) =>
        entry.isFile() && /^(licen[cs]e|notice|copyright|copying|unlicense)/i.test(entry.name),
    )
    .map((entry) => text(join(directory, entry.name)));
  if (bodies.length) return bodies;
  // Published archives missing their workspace license. See docs/v1/LICENSES_1_0.md.
  const [name, version] = id.split(/@(?=\d)/);
  if (name === "@relements/core" && version === "1.0.0") {
    return [`MIT — Renascent Elements (package README). No copyright line supplied.\n\n${mit}`];
  }
  const source = {
    "@vue/devtools-api@6.6.4": "vue-devtools",
    "saxes@6.0.0": "saxes",
    "alloc-stdlib@0.2.2": "alloc-stdlib",
    "alloc-stdlib@0.3.0": "alloc-stdlib",
    "dasp_sample@0.11.0": "dasp-sample",
    "dlopen2@0.8.2": "dlopen2",
    "mac-notification-sys@0.6.15": "mac-notification-sys",
    "uuid-simd@0.8.0": "simd",
    "vsimd@0.8.0": "simd",
    "webview2-com@0.38.2": "webview2-rs",
    "webview2-com-sys@0.38.2": "webview2-rs",
  }[id];
  if (source) return [supplemental(source)];
  if (["block2", "dispatch2", "objc2"].includes(name) || name.startsWith("objc2-")) {
    const rev = json(join(directory, ".cargo_vcs_info.json")).git.sha1;
    if (["b4167b58", "8852b424", "7b1abfd7", "8d214f54"].includes(rev.slice(0, 8))) {
      return [supplemental("objc2"), mit];
    }
  }
  throw new Error(`Missing license text for ${id}. Inspect its published source.`);
}

function add(kind, pkg, directory, scope) {
  const id = `${pkg.name}@${pkg.version}`;
  const key = `${kind} ${id}`;
  if (!pkg.license) throw new Error(`Missing license declaration for ${key}`);
  if (!entries.has(key)) {
    const bodies = packageNotices(directory, id);
    if (pkg.name === "aws-lc-sys") {
      bodies.push(
        text(join(directory, "aws-lc/LICENSE")),
        text(join(directory, "aws-lc/third_party/fiat/LICENSE")),
      );
    }
    if (pkg.name === "chrono-tz") bodies.push(text(join(directory, "tz/LICENSE")));
    if (pkg.name === "@tauri-apps/api") {
      bodies.push(text(join(directory, "external/tslib/tslib.es6.js")).split("*/")[0] + "*/");
    }
    if (pkg.name === "webview2-com-sys") {
      const loader = readFileSync(join(directory, "x64/WebView2LoaderStatic.lib"));
      if (digest(loader) !== "0659b741bde6348d4c4a6ec4ceb9af50e3d0048ed9cd3c8659bccbb61fde55ee") {
        throw new Error("Recheck the static loader against Microsoft's matching SDK package.");
      }
      bodies.push(supplemental("webview2-loader"));
    }
    const refs = [...new Set(bodies.map(reference))].sort();
    entries.set(key, { license: pkg.license, refs, scopes: new Set() });
  }
  entries.get(key).scopes.add(scope);
}

function rust() {
  const cargo = (command, ...args) =>
    execFileSync(
      "cargo",
      // Hosted toolchains can force ANSI colors even when stdout is piped.
      [
        command,
        "--color",
        "never",
        "--offline",
        "--locked",
        "--manifest-path",
        "src-tauri/Cargo.toml",
        ...args,
      ],
      {
        encoding: "utf8",
        maxBuffer: 32 * 1024 * 1024,
      },
    );
  const { packages } = JSON.parse(cargo("metadata", "--format-version", "1"));
  const sources = new Map(packages.map((p) => [`${p.name} v${p.version}`, p]));
  for (const target of [
    "aarch64-apple-darwin",
    "x86_64-apple-darwin",
    "x86_64-pc-windows-msvc",
    "x86_64-unknown-linux-gnu",
  ]) {
    const tree = cargo(
      "tree",
      "--target",
      target,
      "--features",
      "tauri/custom-protocol",
      "--edges",
      "normal,no-proc-macro",
      "--prefix",
      "none",
      "--format",
      "{p}",
    );
    for (const row of new Set(tree.trim().split("\n"))) {
      const pkg = sources.get(row.split(" (")[0].trim());
      if (!pkg) throw new Error(`Unknown Cargo package ${row}`);
      if (pkg.name !== "uaw") add("crate", pkg, dirname(pkg.manifest_path), target);
    }
  }
}

async function web() {
  const visited = new Set();
  const root = realpathSync("node_modules");
  // Include the full runtime dependency closure as a conservative superset.
  // Some modules (e.g. LinkeDOM's worker) arrive prebundled in npm.
  function walk(directory) {
    const manifest = join(directory, "package.json");
    for (const name of Object.keys(json(manifest).dependencies ?? {})) {
      const modules = createRequire(manifest).resolve.paths(name);
      const parent = modules.find((path) => existsSync(join(path, name, "package.json")));
      if (!parent) throw new Error(`Missing installed dependency ${name}`);
      const dep = realpathSync(join(parent, name));
      if (visited.has(dep)) continue;
      visited.add(dep);
      add("npm", json(join(dep, "package.json")), dep, "dependency");
      walk(dep);
    }
  }
  walk(process.cwd());
  for (const name of ["vite", "esbuild"]) {
    const dir = join(root, name);
    add("npm", json(join(dir, "package.json")), dir, "build helpers");
  }

  function observe(id, scope) {
    const path = id.replace(/^\0/, "").replaceAll("\\", "/").split("?")[0];
    if (!path.includes("node_modules/")) return;
    const prefix = path.slice(0, path.lastIndexOf("node_modules/") + "node_modules/".length);
    const name = path.slice(prefix.length).match(/^(?:@[^/]+\/)?[^/]+/)[0];
    const dir = resolve(prefix, name);
    add("npm", json(join(dir, "package.json")), dir, scope);
  }
  const collector = (scope) => ({
    name: "uaw-notices",
    generateBundle(_, outputs) {
      for (const output of Object.values(outputs)) {
        const ids =
          output.type === "chunk" ? Object.keys(output.modules) : output.originalFileNames;
        for (const id of ids) observe(id, scope);
      }
    },
  });
  const config = appConfig(observe);
  config.plugins.push(collector("ui"));
  const worker = config.worker.plugins;
  config.worker.plugins = () => [...worker(), collector("worker")];
  await build({ ...config, configFile: false, build: { write: false }, logLevel: "error" });
  for (const [name, scope] of [
    ["@jitl/quickjs-singlefile-browser-release-sync", "worker"],
    ["@fontsource-variable/inter", "ui"],
    ["@fontsource-variable/newsreader", "ui"],
    ["@lucide/vue", "ui"],
    ["react-dom", "guest"],
    ["elkjs", "diagram"],
  ]) {
    if (
      ![...entries].some(([id, entry]) => id.startsWith(`npm ${name}@`) && entry.scopes.has(scope))
    ) {
      throw new Error(`Expected ${name} in ${scope}. Review renderer and bundled assets.`);
    }
  }
}

function render() {
  const items = [...entries.keys()].sort().map((id) => {
    const { license, refs, scopes } = entries.get(id);
    if (scopes.size > 1) scopes.delete("dependency");
    return `${id} | ${license} | ${[...scopes].sort().join(", ")} | ${refs.join(", ")}`;
  });
  const preamble = `Unified Agentic Workspace • Third-party notices
Generated by scripts/notices.mjs. Keep this file with UAW.

Packages retain their own terms. Each row identifies a version, its declared
terms, its target or bundle, and references to the full notices below.
Cargo lists normal dependencies of the four desktop targets. Frontend scope
comes from Vite and esbuild. "dependency" includes transitive and prebundled
inputs without a separate emitted module. Some unused code may be listed.

Source and additional notices

• ELK.js 0.11.1 (EPL-2.0), Copyright (c) 2017, 2021 Kiel University and
  others. Its source is available under EPL-2.0. Download the JS sources and
  build instructions at https://github.com/kieler/elkjs/tree/572e73323791d05f09b0815ff639af2b67f202ab
  and Eclipse Layout Kernel at https://github.com/eclipse-elk/elk/tree/v0.11.0
  The npm distribution is https://registry.npmjs.org/elkjs/-/elkjs-0.11.1.tgz
• option-ext 0.2.0 (MPL-2.0) source is available under MPL-2.0 at
  https://static.crates.io/crates/option-ext/option-ext-0.2.0.crate
• DOMPurify is used under Apache-2.0. For other dependencies offering
  alternatives see the included terms. Transitive code retains its own terms.
• Lucide includes icons derived from Feather (MIT), see ${reference(supplemental("feather"))}.
• LinkeDOM worker includes XRegExp excerpts (c) 2007-2020 Steven Levithan
  (MIT, ${reference(mit)}) and Google LLC code (Copyright 2026, Apache-2.0).
• QuickJS 2025-09-13, revision f1139494 is embedded in WebAssembly. See
  @jitl/quickjs-singlefile-browser-release-sync for both QuickJS notices.
  Emscripten 5.0.1 and musl notices: ${reference(supplemental("emscripten"))}, ${reference(supplemental("musl"))}.
• libsqlite3-sys bundles SQLite 3.46.0, dedicated to the public domain.
  https://www.sqlite.org/copyright.html
• chrono-tz includes IANA time zone data 2025b. AWS-LC includes BoringSSL,
  OpenSSL and Fiat code. See the crate rows for nested notices.
• On Windows, webview2-com-sys includes Microsoft's WebView2LoaderStatic
  from Microsoft.Web.WebView2 1.0.3650.58. See its row for the SDK license.
• Rust standard library, The Rust Project Developers. Apache-2.0 or MIT
  with exceptions documented in the corresponding toolchain's
  share/doc/rust/COPYRIGHT-library.html. https://thanks.rust-lang.org/

See docs/v1/LICENSES_1_0.md in the source distribution for inventory scope,
platform packaging review and unresolved attributions.

Package | Declared license | Scope | Notice IDs`;
  const sections = [...texts.keys()].sort().map((id) => `----- ${id} -----\n\n${texts.get(id)}`);
  return [preamble, items.join("\n"), "", sections.join("\n\n"), ""].join("\n");
}

const mode = process.argv[2];
if (!["--write", "--check"].includes(mode)) throw new Error("Expected --write or --check");
rust();
await web();
const output = render();
if (mode === "--write") writeFileSync(file, output);
else if (text(file).replaceAll("\r\n", "\n") !== output) {
  throw new Error(`Stale ${file}. Run node scripts/notices.mjs --write and review the diff.`);
}
const count = (kind) => [...entries.keys()].filter((id) => id.startsWith(kind)).length;
console.log(
  `${file}: ${count("crate")} crates, ${count("npm")} npm packages, ${texts.size} distinct notices.`,
);

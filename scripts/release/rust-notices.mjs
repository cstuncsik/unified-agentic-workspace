import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";

// Use the build toolchain's notices, including sources outside Cargo.lock.
// Keep the HTML's relative links to the original license texts intact.
export function rustNotices() {
  const sysroot = execFileSync("rustc", ["--print", "sysroot"], { encoding: "utf8" }).trim();
  const docs = path.join(sysroot, "share/doc/rust");
  const index = "COPYRIGHT-library.html";
  assert.ok(fs.existsSync(path.join(docs, index)), "Install the matching rust-docs component");
  const licenses = fs.readdirSync(path.join(docs, "licenses")).sort();
  for (const name of ["MIT.txt", "Apache-2.0.txt"]) assert.ok(licenses.includes(name));
  const names = [index, ...licenses.map((name) => "licenses/" + name)];
  return Object.fromEntries(
    names.map((name) => {
      const source = path.join(docs, name);
      assert.ok(fs.lstatSync(source).isFile() && fs.statSync(source).size > 0);
      return [source, "rust/" + name];
    }),
  );
}

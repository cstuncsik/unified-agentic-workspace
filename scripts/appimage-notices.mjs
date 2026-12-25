// Reconcile the extracted payload with the Debian builder's package database.
// This reports evidence for review. A name match alone never establishes origin.
import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import { existsSync, statSync, readFileSync, readdirSync, realpathSync } from "node:fs";
import { basename, join, relative } from "node:path";

const root = process.argv[2];
const hash = (bytes) => createHash("sha256").update(bytes).digest("hex");
if (!root || !existsSync(join(root, "usr/bin/uaw")))
  throw new Error("Expected extracted UAW AppDir");

function* files(dir) {
  for (const entry of readdirSync(dir, { withFileTypes: true })) {
    const path = join(dir, entry.name);
    if (entry.isDirectory()) yield* files(path);
    if (entry.isFile()) yield path;
  }
}

const payload = new Map();
for (const file of files(root)) {
  const bytes = readFileSync(file);
  if (!bytes.subarray(0, 4).equals(Buffer.from([0x7f, 69, 76, 70]))) continue;
  payload.set(relative(root, file), hash(bytes));
}
if (!payload.has("usr/bin/uaw")) throw new Error("No installed UAW ELF");
const names = new Set([...payload.keys()].map((path) => basename(path)));
const candidates = new Map();
const database = execFileSync(
  "dpkg-query",
  ["-W", "-f=${binary:Package}\\t${source:Package}\\t${source:Version}\\n"],
  { encoding: "utf8", maxBuffer: 8 * 1024 * 1024 },
);
for (const row of database.trim().split("\n")) {
  const [pkg, source, version] = row.split("\t");
  const list = `/var/lib/dpkg/info/${pkg}.list`;
  if (!existsSync(list)) continue;
  for (const file of readFileSync(list, "utf8").split("\n")) {
    const name = basename(file);
    const system = /^\/(usr\/)?(bin|lib|lib64)\//;
    if (!names.has(name) || !system.test(file)) continue;
    if (!statSync(file, { throwIfNoEntry: false })?.isFile() || !system.test(realpathSync(file)))
      continue;
    const copyright = `/usr/share/doc/${pkg.split(":")[0]}/copyright`;
    const matches = candidates.get(name) ?? [];
    matches.push({
      pkg,
      source,
      version,
      sha256: hash(readFileSync(file)),
      copyright,
      copyrightSha256: existsSync(copyright) ? hash(readFileSync(copyright)) : null,
    });
    candidates.set(name, matches);
  }
}
let unresolved = 0;
for (const [file, sha256] of payload) {
  const possible = candidates.get(basename(file)) ?? [];
  const matches = possible.filter((entry) => entry.sha256 === sha256 && entry.copyrightSha256);
  // linuxdeploy may rewrite rpaths. Preserve candidate information without
  // silently attributing a rewritten library to the host's version.
  const review = matches.length !== 1;
  if (review) unresolved++;
  console.log(JSON.stringify({ file, sha256, review, candidates: review ? possible : matches }));
}
console.log(
  `AppImage contains ${payload.size} ELF files, ${unresolved} require origin review. Check the outer runtime separately.`,
);

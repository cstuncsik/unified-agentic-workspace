import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { pathToFileURL } from "node:url";

// Debian parses "-rc.1" as the Debian revision, *newer* than stable.
// Use its native prerelease ordering in control only. Never edit signed bytes.
export function debianVersion(release) {
  return release.replace("-rc.", "~rc.");
}

export function prepareDeb(file, release, output) {
  assert.ok(!fs.existsSync(output) && !fs.existsSync(output + ".sig"));
  const version = debianVersion(release);
  const field = (deb, name) =>
    execFileSync("dpkg-deb", ["-f", deb, name], { encoding: "utf8" }).trim();
  assert.equal(field(file, "Package"), "uaw");
  assert.equal(field(file, "Version"), release);
  if (version === release) return fs.copyFileSync(file, output);
  const temp = fs.mkdtempSync(path.join(os.tmpdir(), "uaw-deb-"));
  try {
    execFileSync("dpkg-deb", ["-R", file, temp]);
    const control = path.join(temp, "DEBIAN/control");
    const text = fs.readFileSync(control, "utf8");
    fs.writeFileSync(
      control,
      text.replace("Version: " + release + "\n", "Version: " + version + "\n"),
    );
    execFileSync("dpkg-deb", ["--root-owner-group", "-b", temp, output]);
    assert.equal(field(output, "Version"), version);
    execFileSync("dpkg", ["--compare-versions", version, "lt", release.split("-")[0]]);
  } finally {
    fs.rmSync(temp, { recursive: true, force: true });
  }
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const [file, release, output] = process.argv.slice(2);
  assert.ok(file && release && output, "Expected <original.deb> <semver> <output.deb>");
  prepareDeb(file, release, output);
}

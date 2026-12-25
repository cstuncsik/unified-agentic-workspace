import assert from "node:assert/strict";
import { execFileSync, spawnSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import { assets, config, resources, sha256, version } from "./manifest.mjs";
import { rehearsal } from "./rehearsal.mjs";
import { debianVersion } from "./debian.mjs";
import { rustNotices } from "./rust-notices.mjs";

export const mac = process.platform === "darwin";
export const windows = process.platform === "win32";
export const linux = process.platform === "linux";

export const run = (cmd, args, options = {}) =>
  execFileSync(cmd, args, { encoding: "utf8", timeout: 120_000, ...options }).trim();

export function powershell(script, extra = {}) {
  // Use the inbox Windows PowerShell modules, never the GitHub runner's
  // inherited PowerShell 7 search path in a Windows PowerShell 5 process.
  const home = path.join(process.env.SystemRoot, "System32", "WindowsPowerShell", "v1.0");
  const env = { ...process.env, ...extra };
  for (const key of Object.keys(env)) {
    if (key.toLowerCase() === "psmodulepath") delete env[key];
  }
  env.PSModulePath = path.join(home, "Modules");
  return run(
    path.join(home, "powershell.exe"),
    ["-NoProfile", "-NonInteractive", "-Command", "$ErrorActionPreference = 'Stop'; " + script],
    { env },
  );
}

function notices(dir) {
  for (const file of resources) assert.equal(sha256(path.join(dir, file)), sha256(file));
  for (const [source, file] of Object.entries(rustNotices())) {
    assert.equal(sha256(path.join(dir, file)), sha256(source), file);
  }
  assert.ok(!fs.existsSync(path.join(dir, "sidecar")));
}

export function checkApp(app, release) {
  const contents = path.join(app, "Contents");
  const plist = path.join(contents, "Info.plist");
  const value = (key) => run("plutil", ["-extract", key, "raw", plist]);
  const exe = path.join(contents, "MacOS/uaw");
  assert.deepEqual(run("lipo", ["-archs", exe]).split(/\s+/).sort(), ["arm64", "x86_64"]);
  assert.equal(value("CFBundleIdentifier"), config.identifier);
  assert.equal(value("CFBundleExecutable"), "uaw");
  assert.equal(value("CFBundleShortVersionString"), release.split("-")[0]);
  assert.equal(
    value("CFBundleVersion"),
    release === version ? config.bundle.macOS.bundleVersion : "1.0.0",
  );
  assert.match(value("NSMicrophoneUsageDescription"), /microphone/);
  const dir = path.join(contents, "Resources");
  notices(dir);
  assert.equal(sha256(path.join(dir, "icon.icns")), sha256("src-tauri/icons/icon.icns"));
  run("codesign", ["--verify", "--deep", "--strict", app]);
  const signature = spawnSync("codesign", ["-dvvv", app], { encoding: "utf8", timeout: 10000 });
  assert.equal(signature.status, 0);
  assert.match(signature.stderr, /Signature=adhoc/);
  assert.match(signature.stderr, /flags=.*\bruntime\b/);
  const entitlements = run("codesign", ["-d", "--entitlements", "-", "--xml", app]);
  assert.match(entitlements, /<key>com.apple.security.device.audio-input<\/key>\s*<true\s*\/>/);
  assert.doesNotMatch(
    entitlements,
    /get-task-allow|disable-library-validation|allow-unsigned-executable-memory/,
  );
  console.log("Universal macOS app verified with ad-hoc signature and microphone entitlement");
  return exe;
}

export function copyDmg(source, destination, release) {
  const mount = path.join(path.dirname(destination), "mount");
  run("hdiutil", ["verify", source]);
  run("hdiutil", ["attach", "-readonly", "-nobrowse", "-mountpoint", mount, source]);
  try {
    run("ditto", [path.join(mount, "UAW.app"), destination]);
  } finally {
    run("hdiutil", ["detach", mount]);
  }
  return checkApp(destination, release);
}

export function install(release, root) {
  const [name] = assets(release)[process.platform][linux ? 1 : 0];
  const file = path.join(rehearsal, release, name);
  if (mac) {
    const app = path.join(root, "UAW.app");
    if (fs.existsSync(app)) fs.renameSync(app, path.join(root, "previous.app"));
    const exe = copyDmg(file, app, release);
    const archive = path.join(root, release);
    fs.mkdirSync(archive);
    run("tar", ["-xzf", path.join(rehearsal, release, "UAW.app.tar.gz"), "-C", archive]);
    const updater = checkApp(path.join(archive, "UAW.app"), release);
    assert.equal(sha256(exe), sha256(updater), "DMG and update payloads differ");
    return exe;
  }
  if (windows) {
    const exe = path.join(process.env.LOCALAPPDATA, "UAW", "uaw.exe");
    run(file, ["/S", ...(release === version ? ["/UPDATE"] : [])]);
    const status = powershell(
      `
      Import-Module Microsoft.PowerShell.Security -ErrorAction Stop
      $item = Get-ItemProperty 'HKCU:\\Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\UAW'
      if ($item.DisplayVersion -ne $env:EXPECTED) { throw 'NSIS version mismatch' }
      foreach ($file in @($env:INSTALLER, $env:INSTALLED)) {
        $sig = Get-AuthenticodeSignature -LiteralPath $file
        if ($sig.Status -ne 'NotSigned') { throw "Unexpected signature: $($sig.Status)" }
      }
      (Get-Item -LiteralPath $env:INSTALLED).VersionInfo.ProductName
    `,
      { INSTALLER: file, INSTALLED: exe, EXPECTED: release },
    );
    assert.equal(status, "UAW");
    const bytes = fs.readFileSync(exe);
    assert.equal(bytes.readUInt16LE(bytes.readUInt32LE(0x3c) + 4), 0x8664);
    notices(path.dirname(exe));
    console.log("Unsigned x64 NSIS and installed executable verified");
    return exe;
  }
  assert.equal(run("dpkg-deb", ["-f", file, "Architecture"]), "amd64");
  run("sudo", ["dpkg", "-i", file]);
  assert.equal(run("dpkg-query", ["-W", "-f=${Version}", "uaw"]), debianVersion(release));
  assert.match(run("file", ["/usr/bin/uaw"]), /x86-64/);
  const files = run("dpkg-query", ["-L", "uaw"]).split("\n");
  assert.ok(files.some((p) => p.endsWith(".desktop")));
  assert.ok(files.some((p) => p.endsWith(".png")));
  assert.ok(!files.some((p) => p.includes("/sidecar/")));
  notices(path.dirname(files.find((p) => p.endsWith("/THIRD_PARTY_NOTICES.txt"))));
  console.log("Installed amd64 Debian package verified");
  return "/usr/bin/uaw";
}

export function inspectImage(root) {
  const [name] = assets(version).linux[0];
  const appImage = path.join(rehearsal, version, name);
  fs.chmodSync(appImage, 0o755);
  run(appImage, ["--appimage-extract"], { cwd: root, maxBuffer: 16 * 1024 * 1024 });
  const appDir = path.join(root, "squashfs-root");
  const files = run("find", [appDir, "-name", "THIRD_PARTY_NOTICES.txt"]);
  notices(path.dirname(files));
  assert.match(run("file", ["-L", path.join(appDir, "usr/bin/uaw")]), /x86-64/);
  execFileSync(process.execPath, ["scripts/appimage-notices.mjs", appDir], { stdio: "inherit" });
  run(appImage, ["--appimage-extract-and-run", "--run-due"]);
  console.log("AppImage extraction, resources and extract-and-run headless invocation passed");
}

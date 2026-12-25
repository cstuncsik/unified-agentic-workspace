import { $, browser, expect } from "@wdio/globals";
import { legacyFixture } from "../legacy-fixture";
import fs from "node:fs";
import { DatabaseSync } from "node:sqlite";

// WDIO imports specs after beforeSession creates the empty test directory and
// before the driver starts the application. A Mocha before() would be too late.
const base = process.env.UAW_TEST_DATA_DIR!;
if (!base || fs.readdirSync(base).length) throw new Error("Expected a fresh WDIO profile");
const { seedLegacy, snapshotLegacy, file } = legacyFixture(base);
seedLegacy();
const original = snapshotLegacy();

async function expectShell(theme: string, launches: number) {
  const message = await $('textarea[aria-label="Message"]');
  await message.waitForDisplayed({ timeout: 30_000 });
  expect(await message.getValue()).toBe("");
  expect(await browser.execute(() => document.documentElement.className)).toBe(
    `theme-renascent-${theme}`,
  );
  expect(await browser.execute(() => localStorage.getItem("uaw.v1.theme"))).toBe(theme);
  expect(snapshotLegacy()).toEqual(original);
  expect(fs.readdirSync(base).filter((name) => name.startsWith("uaw.sqlite-"))).toEqual([]);
  expect(fs.existsSync(file("command-ran"))).toBe(false);
  expect(fs.existsSync(file("v1/keystore"))).toBe(false);
  for (const dir of ["attachments", "worktrees", "transcripts"]) {
    expect(fs.readdirSync(file(`v1/${dir}`))).toEqual([]);
  }
  if (process.platform === "linux") {
    const pids = fs.readFileSync(file("launches"), "utf8").trim().split("\n");
    expect(new Set(pids).size).toBe(launches);
  }
  const db = new DatabaseSync(file("v1/chat.sqlite"), { readOnly: true });
  try {
    expect(db.prepare("SELECT id FROM local_profile").all()).toEqual([{ id: 1 }]);
    expect(db.prepare("SELECT name FROM sqlite_master WHERE name = 'workspaces'").all()).toEqual(
      [],
    );
  } finally {
    db.close();
  }
}

describe("isolated desktop profile", () => {
  it("restarts beside a populated 0.1 profile and preserves the new settings", async () => {
    await expectShell("dark", 1);
    await browser.execute(() => localStorage.setItem("uaw.theme", "system"));
    await $("button*=Settings").click();
    const font = await $('[data-testid="font-size"]');
    await font.waitForExist();
    expect(await font.getValue()).toBe("13");
    await $('[data-testid="theme-light"]').click();
    await font.setValue("16");
    await $('[data-testid="settings-save"]').click();
    await browser.waitUntil(() => fs.existsSync(file("v1/config.json")));

    await browser.reloadSession();
    await expectShell("light", 2);
    await $("button*=Settings").click();
    await expect($('[data-testid="font-size"]')).toHaveValue("16");

    // Losing the new preference must fall back to the new default without
    // reading, overwriting or clearing the 0.1 theme.
    await browser.execute(() => localStorage.removeItem("uaw.v1.theme"));
    await browser.reloadSession();
    await expectShell("dark", 3);
    expect(await browser.execute(() => localStorage.getItem("uaw.theme"))).toBe("system");
  });
});

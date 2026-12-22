import { browser, $, expect } from "@wdio/globals";
import * as fs from "node:fs";

import path from "node:path";

const CONFIG = path.join(process.env.UAW_TEST_DATA_DIR!, "v1", "config.json");

/**
 * Saving the form must MERGE into
 * config.json (services/config.rs::merge_edits) — a hand-edited theme and any
 * unknown top-level key survive untouched, and the args textarea's newline
 * split/blank-drop/space-in-arg-intact contract holds at the file level.
 */
describe("settings", () => {
  before(async () => {
    await (await $("h1")).waitForExist({ timeout: 30_000 });
    await browser.setWindowSize(1280, 900);
  });

  it("saves agent args + fontSize, preserving hand-edited theme + unknown keys", async () => {
    // Pre-seed agent values too: the form must LOAD them (not start blank) —
    // merge_edits overwrites every submitted agent, so an empty-loading form
    // would silently erase the user's bin/args on Save.
    fs.writeFileSync(
      CONFIG,
      JSON.stringify({
        keepMe: "yes",
        terminal: { theme: { background: "#0a0a12" } },
        agents: { "claude-code": { bin: "/usr/local/bin/cc" }, codex: { args: ["--pre"] } },
      }),
    );

    await (await $("button*=Settings")).click();
    await (await $('[data-testid="settings-view"]')).waitForExist({ timeout: 10_000 });
    // The form renders only once getForEdit() resolves (the `loaded` gate).
    await (await $('[data-testid="args-claude-code"]')).waitForExist({ timeout: 10_000 });

    // The form is seeded from the file (proves the get_config_for_edit round-trip).
    expect(await (await $('[data-testid="bin-claude-code"]')).getValue()).toBe("/usr/local/bin/cc");
    expect(await (await $('[data-testid="args-codex"]')).getValue()).toBe("--pre");

    // Set the textarea via the DOM + a real "input" event: wdio's setValue treats
    // "\n" as Enter and can collapse blank lines, which would hide the very
    // blank-line-drop behaviour this test needs to prove.
    await browser.execute((val) => {
      const ta = document.querySelector(
        '[data-testid="args-claude-code"]',
      ) as HTMLTextAreaElement | null;
      if (ta) {
        ta.value = val;
        ta.dispatchEvent(new Event("input", { bubbles: true }));
      }
    }, "--uaw-set\n\n--msg hello there");
    await (await $('[data-testid="font-size"]')).setValue("16");

    await $('[data-testid="settings-save"]').click();

    // Poll one "file rewritten" signal; the real assertions are the expects below.
    await browser.waitUntil(
      () => {
        try {
          return JSON.parse(fs.readFileSync(CONFIG, "utf8")).terminal?.fontSize === 16;
        } catch {
          return false;
        }
      },
      { timeout: 10_000, timeoutMsg: "merged config not written" },
    );

    const cfg = JSON.parse(fs.readFileSync(CONFIG, "utf8"));
    expect(cfg.agents["claude-code"].args).toEqual(["--uaw-set", "--msg hello there"]);
    expect(cfg.keepMe).toBe("yes"); // unknown top-level key preserved
    expect(cfg.terminal.theme.background).toBe("#0a0a12"); // hand-edited theme preserved
    // Untouched fields round-trip losslessly (seeded → form → Save → file).
    expect(cfg.agents["claude-code"].bin).toBe("/usr/local/bin/cc");
    expect(cfg.agents.codex.args).toEqual(["--pre"]);
  });

  it("protects malformed config and treats an empty file as editable defaults", async () => {
    await $('[aria-label="Close settings"]').click();
    fs.writeFileSync(CONFIG, "{");
    await $("button*=Settings").click();
    await expect($('[role="alert"]')).toHaveText(expect.stringContaining("invalid"));
    await expect($('[data-testid="settings-save"]')).not.toExist();
    await $('[aria-label="Close settings"]').click();
    expect(fs.readFileSync(CONFIG, "utf8")).toBe("{");

    fs.writeFileSync(CONFIG, "  ");
    await $("button*=Settings").click();
    await expect($('[data-testid="font-size"]')).toHaveValue("13");
    await $('[data-testid="font-size"]').setValue("19");
    await $('[aria-label="Close settings"]').click();
    await $('[data-testid="confirm-dialog"] button[data-variant="ghost"]').click();
    await expect($('[data-testid="font-size"]')).toHaveValue("19");
    await $('[data-testid="settings-save"]').click();
    await expect($('[role="status"]')).toHaveText("Settings saved.");
    expect(JSON.parse(fs.readFileSync(CONFIG, "utf8")).terminal.fontSize).toBe(19);
  });
});

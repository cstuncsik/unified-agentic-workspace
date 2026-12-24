import { browser, $, expect } from "@wdio/globals";
import fs from "node:fs";
import { execFileSync, spawnSync } from "node:child_process";
import path from "node:path";

export const test = (name: string) => $('[data-testid="' + name + '"]');
export const control = (name: string) => $('[aria-label="' + name + '"]');
export const model = () => control("Chat model");
export const input = () => control("Message");
export const review = () => test("destination-review");
export const completed = () => $('article:last-child[data-status="completed"]');
export const row = (title: string) => $('[data-testid="recent-chat"][title="' + title + '"]');

// New chat flushes the previous draft and restores the scratch session.
// Wait for both the session switch and the end of the transition before
// selecting a model, otherwise the selection can land on the previous chat.
export async function openNewChat() {
  await model().waitForEnabled();
  const button = $("button*=New chat");
  await button.click();
  await expect(button).toHaveAttribute("aria-current", "page");
  await model().waitForEnabled();
}

export async function open(title: string) {
  await row(title).click();
  await expect(row(title)).toHaveAttribute("aria-current", "page");
  await browser.waitUntil(
    async () => (await model().isEnabled()) || (await control("Stop response").isExisting()),
  );
}

export async function action(title: string, name: string) {
  // Inactive rows reveal their menu on hover or focus. Give it keyboard
  // focus before clicking so WebKit never targets an invisible control.
  const button = control("Actions for " + title);
  await button.waitForExist();
  await browser.execute((name: string) => {
    const target = Array.from(
      document.querySelectorAll<HTMLButtonElement>("button[aria-label]"),
    ).find((b) => b.getAttribute("aria-label") === name);
    target?.focus();
  }, "Actions for " + title);
  await button.click();
  await control("Chat actions")
    .$("button=" + name)
    .click();
}

export async function saved(prompt: string) {
  // A previous turn can still be the last element until the pending run
  // commits. Re-query on each poll instead of retaining that element.
  await browser.waitUntil(
    async () => (await $("article:last-of-type .prompt").getText()) === prompt,
  );
  await completed().waitForExist();
  await model().waitForEnabled();
}

export async function capture(name: string) {
  const dir = process.env.UAW_SCREENSHOTS;
  if (!dir) return;
  // Let WebKit paint the changed dialog/viewport before taking its snapshot.
  await browser.executeAsync((done: () => void) => {
    requestAnimationFrame(() => requestAnimationFrame(() => done()));
  });
  fs.mkdirSync(dir, { recursive: true });
  // WebKitGTK's WebDriver screenshot endpoint can hang on a modal after
  // reloadSession. In Docker, capture the app rectangle on the isolated Xvfb
  // display instead. Do not read from a developer's desktop.
  if (process.env.UAW_XVFB_CAPTURE !== "1")
    throw new Error("Use the isolated Docker test image for screenshots.");
  const { width, height, x, y } = await browser.getWindowRect();
  execFileSync(
    "import",
    [
      "-window",
      "root",
      "-crop",
      width + "x" + height + "+" + x + "+" + y,
      "-strip",
      path.join(dir, name + ".png"),
    ],
    { timeout: 5000 },
  );
}

export async function addAccount(
  base: string,
  provider: string,
  name: string,
  models?: string,
  secret?: string,
  captureAs?: string,
) {
  await test("add-account").click();
  await test("account-provider").selectByAttribute("value", provider);
  await test("account-name").setValue(name);
  await test("account-endpoint").setValue(base);
  if (secret) await test("account-key").setValue(secret);
  if (models) await test("account-models").setValue(models);
  if (captureAs) await capture(captureAs);
  await test("save-account").click();
  await test("add-account").waitForDisplayed();
}

export async function submit(text: string) {
  await input().setValue(text);
  await control("Send message").waitForEnabled();
  await control("Send message").click();
}

export const xvfb =
  process.platform === "linux" &&
  process.env.DISPLAY === ":99" &&
  (process.env.UAW_XVFB_SHORTCUTS === "1" || process.env.UAW_XVFB_CAPTURE === "1");

export async function quitOnXvfb() {
  if (!xvfb) throw new Error("Only quit the isolated desktop fixture.");
  await $("button*=Settings").click();
  await test("desktop-tab").click();
  await $("button=Quit UAW").click();
  const quit = test("confirm-dialog").$('button[data-variant="danger"]');
  await quit.waitForDisplayed();
  // Let the script return to WebDriver before closing its native app.
  await browser.execute(() => {
    window.setTimeout(() => {
      document
        .querySelector<HTMLButtonElement>(
          '[data-testid="confirm-dialog"] button[data-variant="danger"]',
        )
        ?.click();
    }, 100);
  });
  await browser.waitUntil(() => spawnSync("xdotool", ["search", "--name", "^UAW"]).status === 1);
}

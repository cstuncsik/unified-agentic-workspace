import { browser, $ } from "@wdio/globals";
import fs from "node:fs";
import { execFileSync } from "node:child_process";
import path from "node:path";

export const test = (name: string) => $('[data-testid="' + name + '"]');
export const control = (name: string) => $('[aria-label="' + name + '"]');
export const model = () => control("Chat model");
export const input = () => control("Message");
export const review = () => test("destination-review");
export const completed = () => $('article:last-child[data-status="completed"]');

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

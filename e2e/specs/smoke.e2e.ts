import { browser, $, expect } from "@wdio/globals";

const input = () => $('textarea[aria-label="Message"]');
const openDetails = () => $('[aria-label="Open chat details"]');
const panel = () => $('aside[aria-label="Chat details"]');

describe("conversation shell", () => {
  before(async () => {
    await browser.setWindowSize(1180, 780);
    await input().waitForDisplayed({ timeout: 30_000 });
  });

  it("starts with an empty, local composer and no mandatory setup", async () => {
    await expect(input()).toHaveValue("");
    await expect($('[aria-label="Send message"]')).toBeDisabled();
    await expect($("nav")).toHaveText(expect.stringContaining("New chat"));
    const shell = await $("body").getText();
    expect(shell).not.toMatch(
      /Inbox|Board|Dispatch|New Session|Check for updates|Select workspace/,
    );
    expect(await $("dialog[open]").isExisting()).toBe(false);
  });

  it("starts a draft and preserves it across sidebar and panel changes", async () => {
    await $("button*=Brainstorm").click();
    const draft = await input().getValue();
    expect(draft).toContain("brainstorm");
    await expect(input()).toBeFocused();
    await $('[aria-label="Collapse sidebar"]').click();
    await expect($("#sidebar")).not.toExist();
    await openDetails().click();
    await expect(panel()).toBeDisplayed();
    await expect($("dd")).toHaveText(String(draft.trim().split(/\s+/).length));
    await $('[aria-label="Close chat details"]').click();
    await expect(openDetails()).toBeFocused();
    await $('[aria-label="Expand sidebar"]').click();
    expect(await input().getValue()).toBe(draft);
    await expect($('[aria-label="Send message"]')).toBeDisabled();
  });

  it("guards against accidental draft loss", async () => {
    await $("button*=New chat").click();
    const confirm = await $('[data-testid="confirm-dialog"]');
    await expect(confirm).toBeDisplayed();
    await $("button=Cancel").click();
    expect(await input().getValue()).toContain("brainstorm");
    await $("button*=New chat").click();
    await $("button=Discard").click();
    await expect(input()).toHaveValue("");
    await expect(input()).toBeFocused();
  });

  it("keeps the composer and Settings accessible at minimum width", async () => {
    await browser.setWindowSize(440, 520);
    await $('[aria-label="Expand sidebar"]').waitForDisplayed();
    await expect(input()).toBeDisplayed();
    await $('[aria-label="Expand sidebar"]').click();
    await $("button*=Settings").click();
    await expect($('[data-testid="font-size"]')).toBeDisplayed();
    const fits = await browser.execute(() => {
      const body = document.querySelector(".re-dialog[open] .re-dialog__body")!;
      return body.scrollWidth <= body.clientWidth;
    });
    expect(fits).toBe(true);
    await $('[aria-label="Close settings"]').click();
    await $('[aria-label="Collapse sidebar"]').click();
    await expect(input()).toBeDisplayed();
  });
});

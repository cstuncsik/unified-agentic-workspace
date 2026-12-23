import { $, browser, expect } from "@wdio/globals";
import { addAccount, capture, control, model, saved, submit, test } from "../chat";
import { githubFixture, githubTitle, githubToken, pullUrl, question } from "../github";

const panel = () => control("GitHub pull request");
const badge = () => test("pr-badge");
const tooltip = () => $('[role="tooltip"]');
const refresh = () => control("Refresh pull request");
const desktop = () => browser.setWindowSize(1240, 940);
const text = (s: string) => expect(panel()).toHaveText(expect.stringContaining(s));

async function update() {
  await refresh().waitForEnabled({ timeout: 15000 });
  await refresh().click();
}

describe("GitHub pull requests", () => {
  let fixture: Awaited<ReturnType<typeof githubFixture>>;
  before(async () => {
    fixture = await githubFixture();
    await desktop();
    await control("Connect a provider").waitForDisplayed({ timeout: 30000 });
    await control("Connect a provider").click();
    await addAccount(fixture.endpoint, "ollama", "Local", "qwen3");
    await control("Close settings").click();
    await model().selectByVisibleText("qwen3 · Local");
    await submit(question);
    await saved(question);
  });
  after(() => fixture?.close());
  afterEach(async function () {
    if (this.currentTest?.state === "failed") await capture("github-failure");
  });

  it("looks up the exact fork only after explicit connection, and shows a dated draft on keyboard focus", async () => {
    await $("button*=Settings").click();
    await test("theme-light").click();
    await test("github-tab").click();
    await control("GitHub token").setValue(githubToken);
    await $("button=Connect GitHub").click();
    await $("button=Disconnect GitHub").waitForDisplayed();
    await capture("github-connection");
    await control("Close settings").click();
    expect(fixture.session.requests).toHaveLength(0);
    await control("Open Git and agents").click();
    await test("checkout-path").waitForDisplayed();
    await test("checkout-path").setValue(fixture.root);
    fixture.session.state = "missing";
    await test("checkout-attach").click();
    await panel().waitForDisplayed({ timeout: 15000 });
    await text("No matching");
    await expect(badge()).not.toExist();
    fixture.session.state = "ambiguous";
    await update();
    await text("Multiple possible");
    await expect(badge()).not.toExist();
    fixture.session.state = "draft";
    await update();
    await badge().waitForDisplayed({ timeout: 15000 });
    await expect(badge()).toHaveAttribute("data-state", "draft");
    await text(githubTitle);
    await text("3 passed");
    await text("1 approved");
    await browser.execute(() =>
      document.querySelector<HTMLButtonElement>('[data-testid="pr-badge"]')?.focus(),
    );
    await tooltip().waitForDisplayed();
    for (const label of ["#68", githubTitle, "1 approved", "3 passed", "Cached", "bc40fb99"]) {
      await expect(tooltip()).toHaveText(expect.stringContaining(label));
    }
    await capture("github-draft");
    await browser.keys("Escape");
    await tooltip().waitForExist({ reverse: true });
    await panel().waitForDisplayed();
    await $("button=Change link").click();
    await control("Pull request URL").setValue("https://github.com.evil.test/harbor/atlas/pull/68");
    const count = fixture.session.requests.length;
    await panel().$("button=Link").click();
    await text("Use a URL like");
    expect(fixture.session.requests).toHaveLength(count);
    await control("Pull request URL").setValue(pullUrl);
    await panel().$("button=Link").click();
    await control("Pull request URL").waitForExist({ reverse: true });
    expect(fixture.session.requests[count]).toContain("/pulls/68");
  });

  it("refreshes the head, checks and reviews independently and keeps the association after branch deletion", async () => {
    await $("button*=Settings").click();
    await test("theme-dark").click();
    await control("Close settings").click();
    fixture.session.state = "open";
    await update();
    await expect(badge()).toHaveAttribute("data-state", "open");
    await text("ef513cb7");
    await control("Refresh checks").waitForEnabled();
    const count = fixture.session.requests.length;
    fixture.session.checks = 4;
    await control("Refresh checks").click();
    await text("4 passed");
    expect(fixture.session.requests.slice(count)).toHaveLength(1);
    await control("Refresh reviews").click();
    await refresh().waitForEnabled();
    expect(fixture.session.requests.at(-1)).toContain("/pulls/68/reviews");
    await badge().moveTo();
    await tooltip().waitForDisplayed();
    await capture("github-open-dark");
    fixture.session.state = "closed";
    await update();
    await expect(badge()).toHaveAttribute("data-state", "closed");
    await refresh().waitForEnabled();
    await browser.setWindowSize(440, 760);
    await control("Expand sidebar").waitForExist();
    await panel().scrollIntoView({ block: "center" });
    await text(githubTitle);
    expect(
      await browser.execute(() => {
        const title = document.querySelector<HTMLElement>(
          '[aria-label="GitHub pull request"] strong',
        )!;
        return title.clientWidth >= 200 && title.scrollWidth <= title.clientWidth + 1;
      }),
    ).toBe(true);
    await capture("github-closed-narrow");
    await desktop();
    await control("Collapse sidebar").waitForDisplayed();
    fixture.removeBranch();
    await test("checkout-refresh").click();
    await expect(test("checkout-active")).toHaveText(expect.stringContaining("Detached HEAD"));
    fixture.session.state = "merged";
    await update();
    await expect(badge()).toHaveAttribute("data-state", "merged");
    await text("4 passed");
    await capture("github-merged");
    fixture.session.state = "unauthorized";
    await update();
    await text("Unauthorized");
    fixture.session.state = "offline";
    await browser.reloadSession();
    await desktop();
    await badge().waitForDisplayed({ timeout: 30000 });
    await expect(badge()).toHaveAttribute("data-state", "merged");
    await badge().moveTo();
    await expect(tooltip()).toHaveText(expect.stringContaining("Offline"));
    await expect(tooltip()).toHaveText(expect.stringContaining("Cached"));
    await capture("github-offline");
    expect(fixture.session.prompts).toBe(1);
    expect(fixture.session.rejected).toBe(0);
  });
});

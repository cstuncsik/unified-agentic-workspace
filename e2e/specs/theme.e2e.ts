import { browser, $, expect } from "@wdio/globals";

const palette = () =>
  browser.execute(() => ({
    background: getComputedStyle(document.body).backgroundColor,
    scheme: getComputedStyle(document.body).colorScheme,
    stored: localStorage.getItem("uaw.v1.theme"),
    lightSystem: window.matchMedia("(prefers-color-scheme: light)").matches,
  }));

describe("appearance", () => {
  before(async () => {
    await (await $("h1")).waitForDisplayed({ timeout: 30_000 });
  });

  it("defaults to dark Renascent with the brand gradient", async () => {
    expect((await palette()).scheme).toBe("dark");
    const gradient = await browser.execute(
      () =>
        getComputedStyle(document.querySelector('.re-button[data-variant="brand"]')!)
          .backgroundImage,
    );
    expect(gradient).toContain("gradient");
  });

  it("updates actual screen colors and saves light, dark and system separately", async () => {
    const dark = await palette();
    await $("button*=Settings").click();
    await $('[data-testid="theme-light"]').click();
    const light = await palette();
    expect(light.stored).toBe("light");
    expect(light.scheme).toBe("light");
    expect(light.background).not.toBe(dark.background);

    await $('[data-testid="theme-dark"]').click();
    expect(await palette()).toEqual(dark);
    await $('[data-testid="theme-system"]').click();
    const system = await palette();
    expect(system.stored).toBe("system");
    expect(system.background).toBe(system.lightSystem ? light.background : dark.background);
  });
});

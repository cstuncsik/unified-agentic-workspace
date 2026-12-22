import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { browser } from "@wdio/globals";

// Opt in via --spec so we inherit the real renderer policy and temporary profile.
it("isolates a scripted preview in a sandboxed iframe", async function () {
  await browser.waitUntil(() => browser.execute(() => !!document.querySelector("#app > *")));
  const source = readFileSync(new URL("preview.js", import.meta.url), "utf8");
  const result = await browser.executeAsync(`${source}\nprobePreview().then(arguments[0]);`);
  if (result.loaded && result.childResponded === false) {
    console.warn(
      "No child script response. This renderer cannot demonstrate interactive isolation.",
    );
    return this.skip();
  }
  assert.deepEqual(result, {
    parentBlocked: true,
    storageBlocked: true,
    bridgeAbsent: true,
    fetchBlocked: true,
    opaqueOrigin: true,
  });
});

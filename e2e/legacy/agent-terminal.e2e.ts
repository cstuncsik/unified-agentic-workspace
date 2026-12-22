import { browser, $, $$, expect } from "@wdio/globals";
import fs from "node:fs";
import path from "node:path";
import { execFileSync } from "node:child_process";

const textOf = (selector: string) =>
  browser.execute((sel) => document.querySelector(sel)?.textContent ?? "", selector);

// Text of the currently-visible terminal. Multiple terminals stay mounted (v-show),
// so a bare querySelector would always read the first; pick the one that is shown.
const visibleTermText = () =>
  browser.execute(() => {
    const terms = Array.from(
      document.querySelectorAll('[data-testid="agent-terminal"]'),
    ) as HTMLElement[];
    const vis = terms.find((t) => t.offsetParent !== null) ?? terms[terms.length - 1];
    return vis ? (vis.textContent ?? "") : "";
  });

const REPO = "/tmp/fixture-repo-agent";

/**
 * Milestone 10a end-to-end: open an interactive agent terminal (a fake CLI
 * injected via UAW_AGENT_BIN that prints a banner then echoes stdin) against a
 * worktree, and verify the PTY/xterm round-trip — banner renders, typed input is
 * echoed back, and the session can be stopped. Uses its own fixture repo.
 */
describe("agent terminals", () => {
  before(async () => {
    fs.rmSync(REPO, { recursive: true, force: true });
    fs.mkdirSync(REPO, { recursive: true });
    const git = (args: string[]) => execFileSync("git", ["-C", REPO, ...args], { stdio: "ignore" });
    execFileSync("git", ["init", "-b", "main", REPO], { stdio: "ignore" });
    git(["config", "user.email", "agent@uaw.local"]);
    git(["config", "user.name", "UAW Agent"]);
    fs.writeFileSync(path.join(REPO, "README.md"), "# agent fixture\n");
    git(["add", "."]);
    git(["commit", "-m", "init"]);

    await (await $("h1")).waitForExist({ timeout: 30_000 });
    await browser.setWindowSize(1280, 900);
  });

  it("sets up a code project + repo + worktree", async () => {
    await (await $("button*=Projects")).click();
    await (await $('[aria-label="New project name"]')).setValue("AgentProj");
    await (await $('[aria-label="Project mode"]')).selectByAttribute("value", "code");
    await (await $("button*=Create")).click();
    await (await $('[data-testid="project-row"]')).waitForExist({ timeout: 10_000 });

    await (await $("button*=Sources")).click();
    await (await $('[aria-label="Repository name"]')).setValue("AgentFixture");
    await (await $('[aria-label="Repository path"]')).setValue(REPO);
    await (await $("button*=Attach")).click();
    await (await $('[data-testid="repository-row"]')).waitForExist({ timeout: 10_000 });

    await (await $("button*=Coding")).click();
    await (await $('[aria-label="Coding project"]')).selectByVisibleText("AgentProj");
    await (await $('[aria-label="Coding repository"]')).selectByVisibleText("AgentFixture");
    const base = await $('[aria-label="Base branch"]');
    await browser.waitUntil(async () => base.isEnabled(), { timeout: 10_000 });
    await base.selectByVisibleText("main");
    await (await $('[aria-label="New branch name"]')).setValue("feat/agent");
    await (await $("button*=Create worktree")).click();
    await (await $('[data-testid="coding-row"]')).waitForExist({ timeout: 15_000 });
  });

  it("opens a terminal, renders the agent banner, echoes input, and stops", async () => {
    await (await $("button*=Agents")).click();
    await (await $('[aria-label="Agent worktree"]')).selectByVisibleText("feat/agent");
    // The CLI defaults to the first adapter (Claude Code); UAW_AGENT_BIN makes it
    // run our fake regardless.
    await (await $("button*=New terminal")).click();

    const term = await $('[data-testid="agent-terminal"]');
    await term.waitForExist({ timeout: 10_000 });

    // The fake agent prints AGENT-READY into the PTY → xterm renders it.
    await browser.waitUntil(
      async () => (await textOf('[data-testid="agent-terminal"]')).includes("AGENT-READY"),
      { timeout: 15_000, timeoutMsg: "expected the agent banner to render in the terminal" },
    );

    // Type into the terminal; the fake echoes it back through the PTY.
    await term.click();
    await browser.keys("ping-uaw");
    await browser.keys("Enter");
    await browser.waitUntil(
      async () => (await textOf('[data-testid="agent-terminal"]')).includes("ping-uaw"),
      { timeout: 15_000, timeoutMsg: "expected typed input to be echoed in the terminal" },
    );
    // Leave this terminal running for the next test (multi-tab keep-alive).
  });

  it("isolates streams across tabs and preserves them when switching", async () => {
    // Open a SECOND terminal on the same worktree; the picker keeps its selection.
    await (await $("button*=New terminal")).click();
    await browser.waitUntil(async () => (await $$('[data-testid="agent-tab"]').length) === 2, {
      timeout: 10_000,
      timeoutMsg: "expected a second agent tab to open",
    });

    // The new (active) terminal shows its own banner...
    await browser.waitUntil(async () => (await visibleTermText()).includes("AGENT-READY"), {
      timeout: 15_000,
      timeoutMsg: "expected the second terminal's banner",
    });
    // ...and its own echoed input (the second terminal is the visible one).
    await (await $$('[data-testid="agent-terminal"]'))[1].click();
    await browser.keys("pong-two");
    await browser.keys("Enter");
    await browser.waitUntil(async () => (await visibleTermText()).includes("pong-two"), {
      timeout: 15_000,
      timeoutMsg: "expected the second terminal to echo its own input",
    });

    // Switch back to the first tab: its content survived (keep-alive) and the
    // second tab's input never leaked into it (per-session routing).
    await (await $$('[data-testid="agent-tab"]'))[0].click();
    await browser.waitUntil(
      async () => {
        const t = await visibleTermText();
        return t.includes("ping-uaw") && !t.includes("pong-two");
      },
      {
        timeout: 15_000,
        timeoutMsg: "expected the first terminal to retain its own isolated stream",
      },
    );

    // Stop the active (first) session; a user stop must report 'stopped'
    // (not a kill-induced 'failed').
    await (await $("button*=Stop")).click();
    await browser.waitUntil(
      async () =>
        browser.execute(() =>
          Array.from(document.querySelectorAll('[data-testid="agent-tab"]')).some((el) =>
            (el.textContent ?? "").toLowerCase().includes("stopped"),
          ),
        ),
      { timeout: 15_000, timeoutMsg: "expected the stopped session to report 'stopped'" },
    );
  });

  it("scopes terminal tabs to the workspace and restores the focused tab on return", async () => {
    const tabActive = (index: number) =>
      browser.execute((i) => {
        const tabs = document.querySelectorAll('[data-testid="agent-tab"]');
        return tabs[i] ? tabs[i].classList.contains("tab--active") : false;
      }, index);

    // The two tabs from the previous tests live in the default workspace.
    await browser.waitUntil(async () => (await $$('[data-testid="agent-tab"]').length) === 2, {
      timeout: 10_000,
      timeoutMsg: "expected the default workspace's two tabs",
    });

    // Focus the FIRST tab (so we can verify focus is restored, not reset to last).
    await (await $$('[data-testid="agent-tab"]'))[0].click();
    await browser.waitUntil(async () => tabActive(0), {
      timeout: 5_000,
      timeoutMsg: "expected the first tab to become active",
    });

    // Create + switch to a second workspace — its Agents view shows no terminals.
    await (await $('[aria-label="New workspace"]')).click();
    await (await $('[aria-label="New workspace name"]')).setValue("Other");
    await (await $('button[title="Create"]')).click();
    await browser.waitUntil(async () => (await $$('[data-testid="agent-tab"]').length) === 0, {
      timeout: 10_000,
      timeoutMsg: "expected no agent tabs in the other workspace",
    });

    // Switching back restores the original workspace's terminals AND the tab that
    // was focused (the first one) — not the last.
    await (await $('[aria-label="Select workspace"]')).selectByVisibleText("Default");
    await browser.waitUntil(async () => (await $$('[data-testid="agent-tab"]').length) === 2, {
      timeout: 10_000,
      timeoutMsg: "expected the original workspace's tabs to return after switching back",
    });
    await browser.waitUntil(async () => tabActive(0), {
      timeout: 10_000,
      timeoutMsg: "expected the originally-focused (first) tab to be restored, not the last",
    });
  });

  it("starts a terminal cleanly with a present, valid config.json (no error toast)", async () => {
    // Config is read fresh from UAW_CONFIG_PATH on every spawn (agent_sessions.rs),
    // so writing it right before "New terminal" is enough for THIS spawn to pick it up.
    fs.writeFileSync(
      process.env.UAW_CONFIG_PATH as string,
      JSON.stringify({
        terminal: { fontSize: 16 },
        agents: { "claude-code": { args: ["--uaw-e2e", "a b"] } },
      }),
    );

    await (await $("button*=Agents")).click();
    // The previous test's workspace switch (away and back) clears this select via
    // AgentsView's own workspace-change watcher. Re-selecting it via a native
    // WebDriver click (selectByVisibleText) is set-then-immediately-reverted by a
    // driver/webview timing quirk specific to this reselect-after-programmatic-reset
    // case (confirmed: Vue's v-model briefly reflects the pick, then reverts to "",
    // with no application watcher re-firing to explain it) — so set the value and
    // dispatch its "change" directly in one atomic script, bypassing that path.
    await browser.execute(() => {
      const sel = document.querySelector<HTMLSelectElement>('[aria-label="Agent worktree"]');
      const opt = Array.from(sel?.options ?? []).find((o) => o.text.trim() === "feat/agent");
      if (sel && opt) {
        sel.value = opt.value;
        sel.dispatchEvent(new Event("change", { bubbles: true }));
      }
    });
    await browser.waitUntil(
      async () => (await (await $("button*=New terminal")).getAttribute("disabled")) === null,
      {
        timeout: 10_000,
        timeoutMsg: "expected the worktree selection to stick and enable New terminal",
      },
    );

    await (await $("button*=New terminal")).click();

    const term = await $('[data-testid="agent-terminal"]');
    await term.waitForExist({ timeout: 10_000 });
    await browser.waitUntil(async () => (await visibleTermText()).includes("AGENT-READY"), {
      timeout: 15_000,
      timeoutMsg: "expected the terminal to start cleanly with a present config.json",
    });

    // The fake agent echoes its argv with '|' between elements (run-e2e.sh); the
    // configured args must reach the process with boundaries intact — two elements,
    // the space inside "a b" NOT a separator (exec-style spawn, no shell splitting).
    await browser.waitUntil(
      async () => (await visibleTermText()).includes("ARGV:[--uaw-e2e|a b]"),
      {
        timeout: 15_000,
        timeoutMsg: "expected the configured args to reach the spawned process boundary-intact",
      },
    );

    // A schema-valid config.json must never surface a warning/error toast.
    expect(await $('.re-toast[data-tone="danger"]').isExisting()).toBe(false);
  });
});

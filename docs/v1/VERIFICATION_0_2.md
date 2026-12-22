# UAW 0.2 verification

Recorded on 22 December 2026. The starting point was `f67146a`, the 1.0 planning commit immediately after `v0.1.8`. Both desktop runs used temporary user data. The Linux suite ran under WebKitGTK and Xvfb on arm64.

## Before and after

| Check | Planning commit | 0.2 development build |
| --- | --- | --- |
| Vue and WebDriver TypeScript | Both passed | Both passed |
| Rust on macOS | 189 passed, 2 ignored | 195 unit tests and 1 binary test passed, 2 ignored |
| Rust on Linux | — | 195 unit tests and 1 binary test passed, 2 ignored |
| Vue component tests | No separate suite | 15 passed |
| Linux desktop | 48 tests across 13 specs passed | 9 tests across 4 specs passed |
| Build | Linux debug app | Frontend, macOS application bundle and Linux debug app passed |

The desktop suites exercise different features. The old workspace, inbox, dispatch, review automation and board journeys have retired. Seven [historical integration scenarios](../../e2e/legacy/) remain type-checked for future ports. [Component tests](../../tests/) retain live coverage for read-only transcript replay, completion, on-demand diffs, Markdown sanitization and unsaved artifact edits. Rust still exercises the Git, worktree, PTY, account, sidecar, artifact and config logic.

The original Windows keychain CI filters selected **zero** tests. Each fully qualified `--lib … -- --ignored --exact --list` selector now returns **one** test. The [workflow](../../.github/workflows/keystore.yml) asserts the match and runs the set and get/delete probes in separate processes. Local verification used the listing step with PowerShell and left actual credential writes to Windows CI.

## What the checks prove

- [Engine tests](../../src-tauri/src/engine.rs) open a fresh versioned profile beside populated 0.1 files. [Migration tests](../../src-tauri/src/db/mod.rs) check concurrent startup, WAL, rollback and refusal of incompatible migration histories. [The binary test](../../src-tauri/tests/headless.rs) checks the no-op worker without a shell, GUI or database.
- [Desktop restart](../../e2e/specs/restart.e2e.ts) exercises three processes, an empty executable search path, a fake login shell and a populated 0.1 SQLite fixture. The legacy config, transcript, worktree, database and fake keychain files retain their bytes and modification times. No login shell or configured project check marker appears. The new theme and terminal font size survive restart. Clearing the new theme leaves the old preference intact.
- [Settings](../../e2e/specs/settings.e2e.ts) round-trips existing executables and arguments, preserves terminal colors and unknown fields, blocks saving invalid JSON, and allows editing a blank file. [Appearance](../../e2e/specs/theme.e2e.ts) checks rendered colors across light, dark and system modes. [Smoke tests](../../e2e/specs/smoke.e2e.ts) cover draft retention, confirmation, focus and the 440-pixel layout.
- The local macOS package contained the executable, icon and metadata. A disposable copy used a unique bundle identifier for webview isolation, an unchanged executable, a temporary home, an empty search path and dummy 0.1 data. Two GUI starts and a headless invocation passed. WebDriver interaction coverage comes from Linux.
- Keyboard and pointer checks in Playwright covered dragging, keyboard resizing, draft cancellation, immediate reopening, clearing a multiline draft, panel toggling and focus restoration.

## Repeating the checks

Follow the [development commands](../../README.md#development). `pnpm e2e:docker` builds the real debug app and runs the isolated Linux suite. For a native Linux run, install the dependencies in the [e2e workflow](../../.github/workflows/e2e.yml), then run `pnpm e2e:build` and `bash scripts/run-e2e.sh` with its WebKit environment flags. A local macOS app can be built with `pnpm tauri build --bundles app`.

See the [feasibility matrix](FEASIBILITY_0_2.md) for the scheduler, preview, process tree and MCP results. Windows runtime coverage, a Linux desktop user scheduler and a proven native preview boundary remain outstanding. This build has no active updater or scheduled execution. The next milestone adds provider accounts, model discovery, streaming, cancellation, destination review and persistent messages.

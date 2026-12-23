# UAW 0.7 verification

Recorded 23 December 2026. Development started from `origin/main` at `55582dc`, the merge of [PR #46](https://github.com/cstuncsik/unified-agentic-workspace/pull/46). The [0.6 report and screenshots](VERIFICATION_0_6.md) and [process experiments](FEASIBILITY_0_2.md) supplied the baseline.

## Results

| Check | 0.6 baseline | 0.7 development build |
| --- | --- | --- |
| `pnpm typecheck`, `pnpm e2e:typecheck` and `pnpm build` | Passed | Passed |
| `pnpm test` | 77 passed | 93 passed |
| `cargo test --locked --manifest-path src-tauri/Cargo.toml` | 285 unit tests and 1 headless test | 323 unit tests and 1 headless test |
| Linux WebKitGTK desktop | 29 passed in 8 specs on the cached image | 37 passed in 11 specs |

A second offline run of the 323 library tests also passed on Linux arm64. Docker exhausted its available disk space while linking the additional Rust suite. The retry used an in-memory output directory and stripped debug symbols for the application crate. The macOS Rust tests used `GIT_CONFIG_GLOBAL=/dev/null` to isolate disposable Git fixtures from signing preferences. The two ignored OS keychain probes run separately in the [Windows job](../../.github/workflows/keystore.yml). The initial sandbox disallowed loopback connections and pnpm cache updates. Both passed on the baseline with those permissions. Strict Clippy passed with `cargo clippy --locked --manifest-path src-tauri/Cargo.toml --lib --tests -- -D warnings`. Changed-file rustfmt, Prettier and `git diff --check` passed.

The first full run caught a missing PATH in the legacy PTY tests, a briefly inherited lock after a concurrent fork, and a WebDriver click on an inactive row’s hidden menu. Explicitly setting the PTY search path, unlocking probe and recovery handles on every return, and focusing the menu button before clicking fixed these. A separate desktop check caught a compressed pull request panel. The narrow test measures the rendered panel width.

The [first completed Linux CI desktop run](https://github.com/cstuncsik/unified-agentic-workspace/actions/runs/51439359585) passed the new coding, terminal and GitHub cases but timed out in the existing chat recovery case. New-chat tests now wait for the new session to become current and its model control to be enabled. The recovery case checks the selected model before sending. The [Windows run](https://github.com/cstuncsik/unified-agentic-workspace/actions/runs/51439359786) passed the real keychain round trip, Job Object cleanup, and native file creation, replacement and cancellation tests.

## Repeat the demo

Run `pnpm e2e:docker`. The driver uses a disposable profile and webview per spec. The [coding spec](../../e2e/specs/coding.e2e.ts) uses a [loopback model](../../e2e/tools.ts), a local repository, a synthetic identity and a [one-shot executable](../../scripts/feasibility/agent-fixture.sh). The [terminal](../../e2e/specs/terminal.e2e.ts) and [GitHub](../../e2e/specs/github.e2e.ts) scenarios use separate fixtures. No live model requests, personal credentials, real agent sessions or browser visits are needed. To capture the same cases from the built image, use an empty directory.

```sh
screens=$(mktemp -d)
docker run --rm --network none -e UAW_SCREENSHOTS=/screens \
  -v "$screens:/screens" uaw-e2e
```

1. Open **Harbor connections**, attach the local checkout and create `guide/departures` from `main`. Open a child and verify the same canonical directory and two references. Cleanup is disabled.
2. Inspect the custom executable and explicitly authorize its capability check. Enable edits and delegation. Review the change from Pier 4 to Pier 6 before the first write. Approve the exact text sent to Harbor and separately review its return. The fixture receives the selected text through stdin. It cannot inspect the actual repository. Check the local diff and unchanged primary checkout.
3. Stage an unrelated note. Review and run `verify.sh`, then commit only `harbor.txt`. Compare the tree and index. The note remains staged and out of the commit. Navigate away and back. The test counter remains one.
4. Start a long process in the parent. The child queues for the same checkout. Stop the parent and let the child finish. Archive both, restart and verify the branch, two commits and unchanged execution counters.
5. Connect to the loopback GitHub fixture. Check no match, ambiguous fork matches, automatic association, keyboard and hover details, manual URL validation, changed head, checks, reviews, detached HEAD after branch deletion, unauthorized access and a dated offline cache after restart.
6. In the manual terminal scenario, inspection-only access prevents probing the executable. After explicit permission and trust, check the displayed login, open the terminal, send input, close and reopen the panel, then stop and verify that history does not relaunch it.

## Screenshots

| Checkout and changes | Delegation and processes | GitHub |
| --- | --- | --- |
| [Attach a repository](screenshots/0.7/repository.png) | [Capabilities and identity](screenshots/0.7/capabilities.png) | [Connection](screenshots/0.7/github-connection.png) |
| [Choose a branch](screenshots/0.7/worktree.png) | [Manual terminal](screenshots/0.7/terminal.png) | [Draft on keyboard focus](screenshots/0.7/github-draft.png) |
| [Patch approval](screenshots/0.7/patch.png) | [Delegation review](screenshots/0.7/agent-review.png) | [Open in dark mode](screenshots/0.7/github-open-dark.png) |
| [Local diff](screenshots/0.7/diff.png) | [Delegated progress](screenshots/0.7/agent-progress.png) | [Closed at 440 px](screenshots/0.7/github-closed-narrow.png) |
| [Test approval](screenshots/0.7/tests.png) | [Return review](screenshots/0.7/return.png) | [Merged](screenshots/0.7/github-merged.png) |
| [Commit at 452 px](screenshots/0.7/commit-narrow.png) | [Queued writer](screenshots/0.7/queued.png) | [Offline cache](screenshots/0.7/github-offline.png) |
| [Cleanup safeguards](screenshots/0.7/cleanup.png) | [Scoped cancellation](screenshots/0.7/stopped.png) | |

## Storage, ownership and policy

- Forward migrations [8](../../src-tauri/src/db/chat/0008_checkouts.sql), [9](../../src-tauri/src/db/chat/0009_github.sql) and [10](../../src-tauri/src/db/chat/0010_coding.sql) leave existing conversations unattached. The [upgrade test](../../src-tauri/src/db/mod.rs) opens a populated schema 7 twice and verifies the policy revision, grant, completed and uncertain actions, expired pending decision, interrupted checkpoint, forked calls, budgets and draft limits. History navigation never claims work.
- [Checkout ownership](../../src-tauri/src/checkouts/mod.rs) uses canonical paths and filesystem identities. Registration by discovery cannot confer cleanup rights. Only a UAW directory in its original location can be removed. Cleanup checks references including archived chats, project attachments and active run manifests, takes ownership, checks live Git state and uses ordinary worktree removal. Missing, moved, locked, dirty, ignored, detached, submodule and hidden-index cases fail closed. Branches remain.
- [Writer coordination](../../src-tauri/src/checkouts/lease.rs) uses OS locks under the shared profile. A separate short lock protects changes to the common worktree registry. An interruption leaves a durable marker. Review surviving jobs and files before explicitly confirming recovery for that marker. This coordinates cooperating processes sharing the profile. Other Git clients and editors can still change files.
- [Process tests](../../src-tauri/src/checkouts/tests.rs) launch a second copy of the test executable. They cover path aliases, separate checkout progress, parent release before child acquisition, cancellation, external changes and crash recovery. A lease covers one mutating operation. No parent holds one during model calls, tool approval or a child handoff.
- [Native actions](../../src-tauri/src/chat/tools/native/) reuse the immutable, single-use approval ID and recheck the run, scope, project ceiling, destination, policy and checkout. The proposal binds HEAD, branch, index, configuration, diff, untracked content and action-specific inputs. Commands also bind the executable and literal file arguments, including ignored scripts. Changed inputs require a new proposal. [Coding tests](../../src-tauri/src/chat/tests/coding.rs) inspect file bytes, symlink and hard-link rejection, queued cancellation, revocation, argv, stale scripts, alternate checkout restrictions, budget consumption, commits and preserved staging.
- [Patch publication](../../src-tauri/src/chat/tools/native/files.rs) stages bytes in the pinned parent and rechecks identity, authorization and content before replacement. New files never overwrite an existing name. On Unix, permission changes that cannot be safely preserved block the operation. Linux files with extended attributes are currently unsupported. Windows holds directory handles and uses [ReplaceFileW](https://learn.microsoft.com/en-us/windows/win32/api/winbase/nf-winbase-replacefilew) for an existing file. [Selective commits](../../src-tauri/src/chat/tools/native/commit.rs) lock the live index before copying it, reject hard-linked reflogs and publish the branch only if its old value still matches. Git publishes the ref and index separately. A crash between these operations requires review of the index and lock file.
- The controller retains all ancestor request, concurrency, recursion, spend and time limits. Waiting releases shared operation capacity. A coding child must request its checkout and an allowed subset of definitions. Alternate-checkout and installed-agent permissions do not pass to grandchildren. A hard spending limit blocks installed agents and command execution. [0.6 pricing assumptions](VERIFICATION_0_6.md#shared-limits) still apply.

## Installed agents

| Path | Supported behavior |
| --- | --- |
| [Claude Code](https://code.claude.com/docs/en/headless), [Codex](https://developers.openai.com/codex/noninteractive/), [Gemini CLI](https://geminicli.com/docs/cli/headless/) | Local version and help checks with a disposable HOME observed 2.1.334, 0.173.0 and 0.72.0 respectively. The app checks the installed executable on demand. Manual PTYs and separate metadata probes are supported. Structured output alone cannot enforce UAW’s request count and per-tool approvals. These CLIs stay unavailable for supervised jobs. |
| Manual sessions | Use the CLI’s own login and explicit argv. The launch review binds relative file arguments to the actual checkout, including ignored scripts. Claude can report its account, Codex may report a login method only, and Gemini or other executables may require checking the login manually. UAW reports unknowns. A terminal requires separate launch consent, holds writer ownership and runs with user privileges. Output stays in the live session. |
| Restricted local adapter | Configure a trusted absolute executable without arguments. Its `--uaw-capabilities` JSON response must identify `uaw-local-1`, version, identity, one request, no hooks or discovery and an empty tool list. `--uaw-once` receives a single JSON line containing `prompt` on stdin. It returns a JSON object with `text` and optional input/output token counts and cost. The [fixture](../../scripts/feasibility/agent-fixture.sh) illustrates both. No UAW key, CLI login, project files or network are supplied. Use model delegation with approved native tools for coding that requires repository access. |
| OS support | Local restricted execution was exercised on macOS arm64 using sandbox-exec and in Linux arm64 WebKitGTK using [Landlock](https://docs.kernel.org/userspace-api/landlock.html) ABI 3 or newer and [seccomp](https://docs.kernel.org/userspace-api/seccomp_filter.html). Linux support is limited to arm64 and x86-64. Unsupported systems, including Windows, refuse this adapter. |
| Stop | [Supervision](../../src-tauri/src/agents/process.rs) covers native commands, agent probes, delegated executables and MCP stdio. Unix uses private process groups, descendant identities and an inherited pipe for supervised processes. The fixture detaches a child and ignores graceful termination in the leader. Windows supervised processes start suspended and enter a kill-on-close [Job Object](https://learn.microsoft.com/en-us/windows/win32/procthread/job-objects) before resume. The separate manual Windows PTY joins a job after launch, leaving a startup race. |

## GitHub and remaining limits

- The explicit GitHub.com connection uses a separate OS-keychain reference. Automatic lookup considers the upstream base when present and matches the origin owner, repository and live head ref. A selected host, repository and number persist independently of branch deletion. The [API adapter](../../src-tauri/src/github/api.rs) uses GitHub’s [pull requests](https://docs.github.com/en/rest/pulls/pulls), [check runs](https://docs.github.com/en/rest/checks/runs) and [reviews](https://docs.github.com/en/rest/pulls/reviews) endpoints. Review summaries concern the current head. The indicators do not determine merge eligibility. Responses over 4 MiB or more than one page of 100 items can leave details unavailable. Opening reconstructs the validated GitHub URL. Live GitHub, browser launch and vendor authentication were not tested.
- Git inspection targets local UTF-8 repositories. Configuration includes, custom filters, partial clones and alternate object stores can block operations. Git reads are bounded to 8 MiB per output and 64 MiB combined for untracked files, index and config. Native edits accept a conservative subset of paths and UTF-8 files up to 32 KiB. Commits require a named branch, repository-local author and email, and selected unstaged text files. There is no signing, hook execution, deletion or conflict resolution in this commit path.
- A checkout separates files only. Reviewed commands, repository tests and trusted manual CLIs can use the user’s OS permissions, read credentials, start processes and cause external effects. Executable and direct argument checks cannot pin all interpreted inputs or dependencies, eliminate races with outside writers, or undo a dispatched action. A Unix process that detaches immediately and closes inherited descriptors may evade observation. Unconfirmed cleanup requires inspection and explicit recovery.
- SQLite remains unencrypted. Reviewed text, changes, tool results and PR metadata can contain confidential material. Avoid secrets in prompts, command arguments and file content. Secret-pattern filtering cannot recognize every free-form value. Use synthetic data for desktop screenshots. Native Windows and macOS desktop layouts still need manual verification.

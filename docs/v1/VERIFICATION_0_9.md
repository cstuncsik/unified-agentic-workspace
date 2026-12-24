# UAW 0.9 verification

[Roadmap](IMPLEMENTATION_ROADMAP.md#09--background-automations-and-desktop-shortcuts) · [Scheduler operation and cleanup](SCHEDULER_0_9.md) · [Dictation and shortcut guide](DESKTOP_0_9.md)

## Weekday briefing

1. Use a disposable debug profile and a loopback chat provider. Add a search integration returning a known answer. Create a chat with two text files and leave a draft in it.
2. In **Automations → New automation**, choose weekdays at 08:00 in Europe/Budapest. Keep the default catch-up policy. Select that chat, the local model and the search integration. Use **Read-only**, review the exact endpoint and check just the first file. Save to a new chat.
3. In the isolated profile automatic registration is intentionally off. Use the [WebDriver fixture](../../e2e/specs/automations.e2e.ts) to advance the UTC deadline and invoke the real binary. Two simultaneous workers produce one occurrence, one search and two provider requests, including the continuation with the search result. The other file, chat history, draft and private reasoning are absent from the wire payload.
4. For the full round trip on Xvfb, the fixture uses **Quit UAW**, checks that the window and desktop lock are gone, then invokes the worker while the app is closed. After relaunching, it opens the result, reviews the context and verifies that the next request includes the original briefing and the follow-up. Also return to the source chat and check its draft. Switch to append mode, start a slow reply, quit and reopen the desktop. The worker retains ownership. Stop from the chat and reopen to see the partial response.
5. Repeat with **Ask**. Close the desktop while an exact action is pending. Reopen and inspect it. Only an explicit decision permits continuation. Try **Preapproved** with the reviewed search query. A different query requires a new decision. In **Unrestricted**, read the warning, consent for just that automation and stop the harmless sleep fixture in the temporary checkout. Disable the rule.
6. For an actual scheduled wake with UAW fully quit, follow the [isolated OS probe](SCHEDULER_0_9.md#repeat-the-isolated-os-wake). It runs a single temporary job under the signed-in user. The automatic test uses a synthetic account and verifies one completed result after reopening the profile.

## Screenshots

These are Linux WebKitGTK captures of the application with synthetic data. The isolated profile banner explains why **Run now** works without installing a real OS task.

| Journey | Views |
| --- | --- |
| Set a time and choose context | [Weekdays](screenshots/0.9/schedule-dark.png) · [Narrow](screenshots/0.9/schedule-narrow.png) · [Source review](screenshots/0.9/sources-dark.png) |
| Control permissions | [Modes and limits](screenshots/0.9/permissions-dark.png) · [Exact rule](screenshots/0.9/preapproved-light.png) · [Unrestricted consent](screenshots/0.9/unrestricted-light.png) |
| Review a pending action | [Light](screenshots/0.9/approval-light.png) · [Narrow](screenshots/0.9/approval-narrow.png) |
| Inspect output and usage | [Dark](screenshots/0.9/result-dark.png) · [Light](screenshots/0.9/result-light.png) · [Narrow](screenshots/0.9/result-narrow.png) |
| Interrupt and recover | [Stop](screenshots/0.9/stop-light.png) · [Narrow](screenshots/0.9/stop-narrow.png) · [Uncertain outcome](screenshots/0.9/recovery-light.png) · [Live worker after restart](screenshots/0.9/worker-reopened.png) |
| Reopen after Quit | [Briefing and follow-up in the same conversation](screenshots/0.9/continued-briefing.png) |
| Configure dictation and a shortcut | [Dark](screenshots/0.9/shortcut-settings-dark.png) · [Light](screenshots/0.9/shortcut-settings-light.png) · [Narrow](screenshots/0.9/shortcut-settings-narrow.png) |
| Record and edit a transcript | [Recording](screenshots/0.9/voice-recording-dark.png) · [Review](screenshots/0.9/voice-review-light.png) · [Quick chat review](screenshots/0.9/voice-review-narrow.png) |
| Continue the same chat | [Compact stream](screenshots/0.9/quick-chat-dark.png) · [Main window](screenshots/0.9/quick-chat-handoff.png) · [Restored draft](screenshots/0.9/quick-chat-light.png) |

## Execution and recovery

- [Schema 12](../../src-tauri/src/db/chat/0012_automations.sql) stores versioned grants, indexed UTC occurrences, owner, heartbeat, deadline, stop intent, decisions, output and usage. Run history survives chat deletion. These records are local and unencrypted. Check them for sensitive information before sharing a profile.
- The [headless entry](../../src-tauri/src/main.rs) precedes Tauri initialization. It exits without creating a missing profile. The desktop keeps its exclusive writer lock for interactive work. A worker owns a separate OS file lock. Opening an active chat or advancing the clock cannot revoke a live worker's ownership.
- [Queue transitions](../../src-tauri/src/automation/queue.rs) serialize claims under SQLite WAL. A unique scheduled instant prevents replay. Manual runs and retries have separate identities. A busy chat holds an append, which coalesces with later deadlines. A deliberate pause skips time spent paused. A disabled rule requires editing and saving again.
- [Calendar tests](../../src-tauri/src/automation/calendar.rs) use controlled UTC instants for long sleep, a repeated autumn minute, a spring gap and missed one-time runs. A repeated minute runs once at its first offset. A gap advances to the next valid minute that day. Wakes within two minutes count as on time. Quiet hours use the schedule's zone. Notifications are generic and optional.
- [Context and grants](../../src-tauri/src/chat/scheduled.rs) reuse the chat projection with explicit sources. Only the reviewed selections go to the destination. An artifact is a pinned reference. Revalidation covers account revision, model, project scope, sources, tools, checkout and policy. No agent login or alternative provider is selected on failure.
- [Permission checks](../../src-tauri/src/chat/tools/policy.rs) run in Rust. Ask and unmatched preapprovals persist the exact proposed action and validated continuation. The worker exits while waiting. Resuming checks the proposal again and preserves budget usage. Tool calls in a scheduled batch proceed in order. Commands, tests and commits require individual review in Preapproved mode because argument matching cannot pin the executable or staged content.
- Automatic delegation keeps the same account and model. Children have no tools in Ask and Preapproved. Read-only blocks delegation. Unrestricted children can use only a subset of reviewed tools and share the root limits. The only supported installed target is a verified, sandboxed custom one-shot agent with no extra tools or spending cap. Unsupported capabilities fail closed.
- Stop targets the run and its active descendants. The worker waits for process supervision before releasing the checkout. Unconfirmed cleanup and [abandoned work](../../src-tauri/src/automation/worker.rs) require inspection. An external effect or billable request may already have occurred. A later wake does not rerun an uncertain occurrence. Retry is an explicit new attempt and may charge again.
- The worker disables [macOS Keychain interaction](https://developer.apple.com/documentation/security/seckeychainsetuserinteractionallowed(_:)), reads only unlocked [Secret Service items](https://specifications.freedesktop.org/secret-service/latest/org.freedesktop.Secret.Service.html) on Linux and uses [Windows Credential Manager](https://learn.microsoft.com/en-us/windows/win32/api/wincred/nf-wincred-credreadw) on Windows. The unavailable-store test simulates a backend error without locking a personal keychain.

## Local results

The baseline came from an archive of main at [b6f9e15](https://github.com/cstuncsik/unified-agentic-workspace/commit/b6f9e15dbd62945f82d8557064a5e85adb57beb8). Both versions used disposable profiles. Loopback sockets needed permission outside the workspace sandbox. Git's global configuration was disabled for Rust fixtures. The existing large Vite chunk warning remains.

| Check | 0.8 baseline | 0.9 |
| --- | --- | --- |
| Rust on macOS arm64 | 344 unit, 1 headless passed | 372 unit, 3 headless passed. The same counts passed on Linux arm64. Three opt-in probes excluded from the normal run |
| Vue and TypeScript | 121 tests, both type checks and build passed | 143 tests, both type checks and production build passed |
| Linux arm64, WebKitGTK and Xvfb | 43 cases across 12 specs passed | 54 cases across 14 specs passed |
| Isolated OS wake | Earlier marker probe only | Actual macOS worker execution verified separately |

Run from the repository root with the [development prerequisites](../../README.md#development).

```sh
pnpm install --frozen-lockfile
pnpm typecheck
pnpm e2e:typecheck
pnpm test
pnpm build
GIT_CONFIG_GLOBAL=/dev/null cargo test --locked --manifest-path src-tauri/Cargo.toml
cargo clippy --locked --manifest-path src-tauri/Cargo.toml --lib --tests -- -D warnings
git diff --check origin/main
git diff --name-only origin/main -- '*.rs' | xargs rustfmt --edition 2021 --config skip_children=true --check
git diff --name-only origin/main -- '*.ts' '*.vue' '*.json' '*.yml' | xargs node_modules/.bin/prettier --check
pnpm e2e:docker
```

The local Linux run used the equivalent debug Tauri build and WebDriver commands in an isolated Debian container with Xvfb, a separate target directory, synthetic audio and loopback servers. To capture the desktop journeys, set `UAW_SCREENSHOTS` to a writable directory inside the test environment. The [headless tests](../../src-tauri/tests/headless.rs) hold a write lock during worker startup, race two binaries, reopen the desktop engine during streaming, force a stale heartbeat, stop a live run and kill a worker. The [automation tests](../../src-tauri/src/automation/tests.rs) also simulate a refused connection, missing model, unavailable key store, stale consent, changed endpoint, busy chat and exhausted budget. The migration test upgrades a populated schema 11 database. The desktop crash fixture kills the worker after the loopback search service observes a request. Reopening and waking again leave the request count unchanged until confirmed retry.

## Hosted evidence

The [implementation at 8664675](https://github.com/cstuncsik/unified-agentic-workspace/commit/86646750d3355e19bf8576e9484adef95cbb15ea) passed all four jobs. Both scheduler logs show an executed `real_os_wake` test and a successful result. The OS probes each used a unique, temporary job. Neither required a persistent registration on the runner.

- [Ubuntu 24.04](https://github.com/cstuncsik/unified-agentic-workspace/actions/runs/51627626558/job/159578912277) passed 54 desktop cases in 14 specs, 372 Rust unit tests and three headless tests. A transient systemd user timer started the debug worker. The test checked the single result, worker exit and removal of the service and timer.
- [Windows](https://github.com/cstuncsik/unified-agentic-workspace/actions/runs/51627626510/job/159578823772) passed a real Task Scheduler wake under an interactive principal. A test-only wrapper supplied the isolated profile. The job also passed separate-process Credential Manager storage and retrieval with deletion, Job Object cancellation, five file tests and five calendar tests.
- [Windows WebView2](https://github.com/cstuncsik/unified-agentic-workspace/actions/runs/51627626545/job/159578812679) passed all six preview formats, interaction, host isolation, Stop and recovery with zero connections to the loopback sentinel. [Prune tests](https://github.com/cstuncsik/unified-agentic-workspace/actions/runs/51627626498/job/159578762476) passed. Release jobs were skipped.

The unmodified macOS embedded preview probe timed out twice on 0.9 during import and Markdown checks. The same probe also timed out on the clean 0.8 archive during the code check. The full 0.9 probe passed with `backgroundThrottling: "disabled"` added only to the temporary incognito test window in the [probe overrides](../../scripts/feasibility/artifacts.mjs). All six formats, host isolation, Stop, recovery and zero loopback connections were verified with that adjustment. Production throttling and CSP were unchanged. The original macOS probe remains sensitive to window scheduling in this environment.

## Platform evidence and remaining checks

| Platform | Verified locally or on CI | Remaining checks |
| --- | --- | --- |
| macOS arm64 | Rust, headless worker races and a real temporary launchd wake while the GUI was quit. The probe checks the absence of the job, file and process afterward. | Signed microphone access, shortcut handling, installed recurring startup, real locked credentials and notification delivery |
| Linux arm64 | Real desktop and worker processes. X11 shortcut conflict, rebind, Close, Quit, synthetic dictation, cancellation, handoff and restart. Unit syntax checked with systemd-analyze. A real user timer ran on Ubuntu CI. | The container has no systemd user bus. Verify the installed recurring units across reboot in a signed-in session. Wayland global bindings are unavailable. Xvfb has no window manager. |
| Windows | PowerShell scripts parsed on macOS. Windows CI passed Task Scheduler, Credential Manager, Job Objects, files, calendar logic and embedded previews. | No local Windows desktop. Verify installed recurring registration, shortcut behavior and toasts on a signed-in desktop. |

The [Linux](../../.github/workflows/e2e.yml) and [Windows](../../.github/workflows/keystore.yml) jobs report explicit skips when a user scheduler is unavailable. A green job alone cannot confirm a wake. The draft PR records the hosted results. No personal microphone input, paid provider, personal keychain entry or persistent test registration is needed. Hardware sleep, reboot, microphone permission dialogs, real speech quality and delivery to a lock screen are outside the fixture evidence.

WebDriver removes temporary profiles and checkouts. The signed-in probe uses a unique name and checks cleanup even after failure. For an installed app, disable the last rule, wait for active work to finish, quit and run `uaw --remove-scheduler` before removing the executable. The command leaves local data intact. See [cleanup and recovery](SCHEDULER_0_9.md#moving-and-removing-the-app).

# Installed Linux desktop verification

[Release evidence](VERIFICATION_1_0.md) · [Product journeys](PRD.md#what-should-feel-effortless) · [Scheduler recovery](SCHEDULER_0_9.md#moving-and-removing-the-app)

## Installed results on Ubuntu 24.04.5 x64

**Passed** on the [hosted runner at 97e8d9e](https://github.com/cstuncsik/unified-agentic-workspace/actions/runs/51654963590/job/159669954261). This used WebKitGTK and WebDriver 2.52.6-0ubuntu0.24.04.2, Wry 0.55.1, tauri-driver 2.0.6, systemd 255.4-1ubuntu8.19, Rust 1.101.0, Node 22.23.5, pnpm 11.3.0 and Tauri CLI 2.11.2.

- Inspected the x64 AppImage and ran its headless command using extract-and-run. See [remaining attribution checks](LICENSES_1_0.md). FUSE and an installed AppImage desktop remain unverified.
- Installed both x64 Debian previews in sequence. Observed one request and one result on a recurring wake after GUI termination. A duplicate invocation had no effect. Checked a path change, rejection of a damaged updater, recovery, upgrade, stale-copy refusal, disable, re-enable, uninstall and retained data.
- Reinstalled 1.0.0~rc.1 and ran all four journeys. The seven WebDriver specs passed 31 cases in 113 seconds. A separate user-timer run passed the selected-source briefing after actual Quit in nine seconds. The scheduler and profile guards passed. The last step removed the Debian package.
- A single 500-chat plus 200-turn sample took 1,412 ms to restart, 398 ms to search and 707 ms to open. Light and dark profile text measured 5.86∶1 and 7.36∶1. AT-SPI was unavailable on this runner. See the [separate Orca run](ACCESSIBILITY_1_0.md).

The private build's SHA-256 digests were `5125deef33648069687ccff7880fdbff998539d1c91f27b5501e4c1f7f19b3fc` for Debian and `c2cb6f156601a3d4bff29d6e02ebde983d128c3f279cd39c547436ff58ca1595` for AppImage. Each rehearsal generates a new key. These values identify that run only.

## Installed results on Debian 12 arm64

**Passed** on December 24, 2026. All 31 cases ran across seven specs with zero skips. The first run took 100 seconds. The repeat after the lock and accessibility fixes took 121 seconds. The installed package version was `1.0.0~rc.1` and Settings showed `1.0.0-rc.1`, Preview and checks off. The executable, license and notices matched the bundle and source files byte for byte. After testing, scheduler removal returned success, dpkg removed the package and `/usr/bin/uaw` was absent. This is extra arm64 evidence. The Linux release target is x86-64.

| Installed flow | Result and screenshots from the private test profile |
| --- | --- |
| Standalone chat and handoff | **Passed** with a missing credential service and no optional commands on PATH. Cancelling [destination review](screenshots/1.0/destination-review.png) sent nothing. The approved request contained exactly the first question, answer and follow-up. |
| Pricing branch and return | **Passed**. The [margin calculation](screenshots/1.0/margin.png) started without inherited messages. Only the reviewed conclusion joined the existing [launch plan](screenshots/1.0/launch-plan.png). Also checked a [452 px window](screenshots/1.0/launch-narrow.png). |
| Local code through PR | **Passed** for real Git, a controlled agent, [diff review](screenshots/1.0/diff.png), a passing test, commit and restart. **Simulated** the saved [draft PR](screenshots/1.0/pull-request.png) and browser handoff. |
| Weekday briefing | **Passed** for selected sources, full Quit, one explicit installed worker invocation, restart and [continuation](screenshots/1.0/continued-briefing.png). **Unverified in Docker** for the OS wake itself. A separate run checked [approval after a worker paused](screenshots/1.0/approval-light.png). |
| Voice and notifications | **Passed** for X11 shortcut conflict and handoff, [transcript review](screenshots/1.0/voice-review-light.png), D-Bus notification content and quiet hours. **Simulated** microphone input, speech recognition, model replies and search. |

The [dark](screenshots/1.0/updates-dark.png) and [light](screenshots/1.0/updates-light.png) Settings captures show the focused Updates button after Ctrl+comma, Tab and Enter. The next Tab focused the explanation of why updates are off, with a description pointing to the verified installer guidance. Escape returned to chat. The profile text measured 7.36∶1 and 5.86∶1 respectively, using the computed foreground and nearest opaque background. The dialog body stayed within its horizontal scroll bounds at 580 × 800 with 125% CSS zoom. This is a sample of keyboard behavior and rendered styles. Physical display scaling, microphone permissions, notification presentation, sleep, reboot, real OS credential storage and full assistive technology workflows need separate evidence. No production signature, key or feed was used.

### Populated history

After the three chat threads, the [launch test](../../e2e/installed/launch.e2e.ts) quits UAW, inserts 500 additional conversations and a 200-turn chain in SQLite, then reopens and finds [Részletek 東京 423](screenshots/1.0/history.png) from the keyboard. Timings include WebDriver overhead. The last milestone is DOM presence. It does not measure paint or scroll smoothness.

For a comparison with 0.9, run that spec without screenshots and omit both calls to `inspectUpdates` in a temporary copy for both versions. Reinstall each package and create a fresh profile for each sample. The table shows medians in milliseconds, with the full range in parentheses. Three pairs ran baseline first and three in reverse order. This comparison used the first candidate at `2b37f75`, before the lock and accessibility changes.

| Interval | 0.9.0-dev.0 | 1.0.0-rc.1 |
| --- | --- | --- |
| Session reload to enabled model selector | 474 (412–514) | 521 (399–1,226) |
| Ctrl+K through typing and first visible result | 355 (295–383) | 352 (300–600) |
| Enter to the 200th chat turn in the DOM | 329 (293–387) | 386 (289–1,024) |

Restart and opening the long thread took about 47 and 57 ms longer at the median. All three maxima on the candidate occurred in a single run. After the lock and accessibility changes, one full installed suite measured 540, 359 and 313 ms respectively. These few samples on a shared development machine leave the cause uncertain. Verify on release hardware before making a performance claim. The Japanese title needed an installed fallback font. The Docker target includes Noto CJK for the test.

### Build and upgrade evidence

This run used the cached Linux E2E toolchain and a private Cargo target mount in disposable Docker containers. The build used Rust 1.100.1, Tauri CLI and Tauri 2.11.2, Node 22.24.0 and pnpm 11.3.0. The desktop ran on WebKitGTK 2.50.6-1~deb12u2 with Wry 0.55.1, tauri-driver 2.0.6, WebdriverIO 9.28.0 and an isolated 1280 × 1024 Xvfb display. The package included the hardened profile locks and the accessibility changes in `index-BchKbUAw.js`. It used `pnpm tauri build --bundles deb -- --locked` and the Debian helper below. These private SHA-256 values identify only this rehearsal. The hosted build additionally supplies notices from the Rust toolchain.

| File | SHA-256 |
| --- | --- |
| Unsigned arm64 Debian package | `9f221df9cfeee5771f00ca2757c40c2225e97751e6f323520223330a7785d8ee` |
| Installed /usr/bin/uaw | `7603793eed5d295861c2d186bd4c12d4dc874afd331cca543c6506db7ca1ba68` |

**Passed** a separate local upgrade rehearsal with a temporary extension of the first two automation cases. Both cases passed again after the lock and accessibility changes in 26 seconds.

1. Build and install the 0.9 baseline at `7b25551` (`0.9.0-dev.0`). Seed the [0.1.8 data fixture](../../e2e/legacy-fixture.ts), run the weekday briefing with attached files and stop at a pending approval. Quit and verify the profile lock is free.
2. Add a saved artifact with a draft, a chat draft and terminal settings. Record [the database rows and config hash](../../scripts/release/fixtures.mjs), check SQLite integrity and foreign keys and record legacy hashes and timestamps.
3. Give dpkg only the first 12 bytes of the new package. It rejected the archive. The installed executable hash and both snapshots stayed the same.
4. Install the full candidate over the baseline. Compare both snapshots again before and after GUI startup. Approve the held action and check that the fixture saw one new query. Disable the schedule, quit, take fresh snapshots, run `--remove-scheduler`, remove the package and check the snapshots again. The executable disappeared and both profiles survived.

The legacy check covers migrated fixture files and a dummy credential reference. It did not launch a 0.1.8 installer or access a personal keychain. The [hosted upgrade test](../../scripts/release/installed.mjs) separately uses two new preview packages.

### Embedded previews and the debug suite

**Passed** six additional installed preview cases, including a repeat in 27 seconds after the lock and accessibility changes. A temporary copy of [the artifact spec](../../e2e/specs/artifacts.e2e.ts) used the real GTK “Export saved artifact source” dialog on the disposable Xvfb display. After “Export version”, focus that dialog with xdotool, select the filename, type a new absolute path in the empty test container outside the profile and press Return. Compare the file at that path against the saved dashboard source. The installed export matched byte for byte. The [interactive dashboard](screenshots/1.0/dashboard-dark.png) responded to input. HTML isolation, Markdown, literal code, SVG, Mermaid, draft recovery, Stop and timeout recovery passed. The attack fixture observed no resource loads.

**Passed** all 54 debug desktop cases across 14 specs, zero skips, in 125 seconds on the same toolchain. The first pass failed one mixed-format preview assertion during concurrent packaging and desktop work. The stage reported `failed` without identifying a cause. The unchanged full suite passed when run separately. No retry inside the test, CSP, timeout or throttling change was needed. The local equivalent of `pnpm e2e:docker` used `pnpm tauri build --debug --no-bundle` with the already built frontend, a private target directory and debug symbols omitted, then `bash scripts/run-e2e.sh` offline.

## Repeat the desktop suite

Use a disposable Linux system. The [Docker target](../../Dockerfile.e2e) builds a release-mode Debian package with the checked-in configuration, applies [Debian prerelease ordering](../../scripts/release/debian.mjs) and installs it with dpkg. Networking is available for build dependencies. The desktop run has only loopback. The image is an internal test environment and contains development tools.

```sh
docker build --target installed -f Dockerfile.e2e -t uaw-installed-test .
docker run --rm --network none uaw-installed-test
```

For optional screenshots, mount a new empty directory on the test container.

```sh
shots=$(mktemp -d)
docker run --rm --network none -e UAW_SCREENSHOTS=/screens \
  --mount "type=bind,source=$shots,target=/screens" uaw-installed-test
```

[WebDriver](../../wdio.conf.ts) starts the installed `/usr/bin/uaw` in a fresh home with its own data, configuration, cache and Xvfb display. The test harness reads the database from that profile. The app receives a decoy `UAW_TEST_DATA_DIR` and must ignore it. No host home, checkouts, credentials, audio devices, display or scheduler should be mounted. A disconnected D-Bus address keeps the Secret Service and user scheduler unavailable. The [ALSA fixture](../../e2e/installed/alsa.conf) supplies synthetic PCM to the release microphone path. The transcription server returns a scripted transcript.

The [hosted Linux rehearsal](../../.github/workflows/release.yml) additionally repeats the final briefing case with the runner's user manager. [The launcher](../../scripts/installed-linux.sh) refuses an existing profile or wake unit and makes a temporary link from the default data location to the empty test profile. Only the real-timer pass uses the runner's systemd user bus. It requires the desktop to register the installed worker, a full Quit, release of the desktop lock, a successful scheduled occurrence within 80 seconds and removal of both units after disabling the last schedule. The test advances the stored UTC deadline while the GUI is closed. Only systemd can invoke the worker during that wait. The profile link and test directory are removed on exit. This pass is separate from Docker's explicit worker invocation.

## What each check observes

| Area | Observable evidence |
| --- | --- |
| [Installation and old data](../../e2e/specs/restart.e2e.ts) | Start without executables on PATH beside a populated legacy database, config, worktree, transcript and key reference. Compare hashes and modification times after three launches. Check that the new theme, settings and profile stay independent. |
| [Chat and pricing](../../e2e/installed/launch.e2e.ts) | Save a dummy key with no Secret Service, verify the error and cleared input, then use two keyless loopback accounts. Fully quit and reopen, cancel sharing, check the next request and attribution. Fork a pricing question, open an independent margin calculation, review both handoffs and compare exactly what returned to the root chat. |
| [Repository and PR](../../e2e/specs/coding.e2e.ts) | Attach a disposable repository, create a worktree, approve an edit and a controlled local agent, inspect the diff, run the test and commit only the reviewed path. Confirm an unrelated staged file survives. Seed a cached draft PR for that commit with an absent key, reopen, inspect the tooltip and send the validated URL to a local xdg-open recorder. No live GitHub or browser request. |
| [Scheduled briefing](../../e2e/specs/automations.e2e.ts) | Approve one source, exclude the other and a draft, quit, run one scheduled occurrence and continue in the result chat. Also race workers, leave an exact decision pending over restart, stop a command and kill a worker after a search. A second wake must leave an uncertain outcome untouched. |
| Notification privacy | Start a private D-Bus daemon and monitor only its notification method. Run an opted-in schedule twice, choosing quiet hours around the current UTC time for the second run. Expect one generic request, no prompt, title or reply, and two completed results. This checks the outgoing message and suppression. It cannot establish display or lock-screen delivery. |
| [Desktop](../../e2e/specs/desktop.e2e.ts) | Test shortcut conflict and rebinding, Close, Quit, interrupted capture, cancellation, transcription review, handoff during streaming and draft recovery without replay. |
| [History](../../e2e/specs/history.e2e.ts) | Check independent drafts, five nested chats, search, keyboard focus, hidden activity, interruption, archival and fork preservation. The separate launch spec times a larger profile with a synthetic multilingual title. |

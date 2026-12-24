# Installed Linux desktop verification

[Release evidence](VERIFICATION_1_0.md) · [Product journeys](PRD.md#what-should-feel-effortless) · [Scheduler recovery](SCHEDULER_0_9.md#moving-and-removing-the-app)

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
| [Desktop](../../e2e/specs/desktop.e2e.ts) | Test shortcut conflict and rebinding, Close, Quit, interrupted capture, cancellation, transcription review, handoff during streaming and draft recovery without replay. |
| [History](../../e2e/specs/history.e2e.ts) | Check independent drafts, five nested chats, search, keyboard focus, hidden activity, interruption, archival and fork preservation. The separate launch spec times a larger profile with a synthetic multilingual title. |

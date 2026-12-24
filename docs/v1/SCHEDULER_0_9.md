# UAW 0.9 scheduler and wake probes

## Operation

UAW asks the signed-in account’s scheduler to wake the installed binary with `--run-due` about once a minute. Only the engine reads schedules or makes execution decisions. No provider identity, account, prompt, file, notification preference, credential or audio goes into the job. No webview or Tauri plugin is initialized for a wake. The computer must be available. Sleep, logout, app moves, OS restrictions and long jobs can delay a wake. Nothing runs while the computer is off.

| Platform | Per-user registration | Recovery |
| --- | --- | --- |
| macOS | [launchd](https://developer.apple.com/library/archive/documentation/MacOSX/Conceptual/BPSystemStartup/Chapters/ScheduledJobs.html) loads `~/Library/LaunchAgents/io.n8n.uaw.v1.wake.plist` into the user’s GUI domain. It uses `RunAtLoad` and a 60-second interval. | Move the app to a permanent location. Check Login Items & Extensions and reopen UAW after signing in. A translocated app path is rejected. |
| Windows | [Task Scheduler](https://learn.microsoft.com/en-us/windows/win32/taskschd/task-scheduler-start-page) uses a root task named `io.n8n.uaw.v1.wake.<user SID>`, an [interactive, limited principal](https://learn.microsoft.com/en-us/powershell/module/scheduledtasks/new-scheduledtaskprincipal), a [repeating trigger](https://learn.microsoft.com/en-us/powershell/module/scheduledtasks/new-scheduledtasktrigger) and [IgnoreNew](https://learn.microsoft.com/en-us/powershell/module/scheduledtasks/new-scheduledtasksettingsset) for overlapping wakes. PowerShell registers the job with profiles disabled. The task runs UAW directly. | Check Task Scheduler service, user task permissions and the Windows PowerShell ScheduledTasks module. Reopen UAW in the signed-in session. |
| Linux | A [systemd user timer](https://www.freedesktop.org/software/systemd/man/latest/systemd.timer.html) and [service](https://www.freedesktop.org/software/systemd/man/latest/systemd.service.html) named `io.n8n.uaw.v1.wake` live under the user’s systemd configuration directory. The timer starts shortly after activation and follows the minute boundary. The AppImage launcher path survives unmounting. | Check `systemctl --user status io.n8n.uaw.v1.wake.timer` in the user session. A missing user bus prevents registration. Reopen UAW when the user manager is available. |

The [calendar](../../src-tauri/src/automation/calendar.rs) accepts a date or selected weekdays, a minute on the local clock and an IANA zone. UTC instants are persisted as epoch seconds. A repeated minute uses its first offset only. A missing minute advances to the first available minute on the same date. A wholly missing local date is omitted from a recurring rule and rejected for a one-time rule. A two-minute grace period covers ordinary wake jitter. Older missed occurrences are counted and coalesced into one catch-up by default. Skip suppresses stale work but still runs an on-time occurrence if the same wake also covers older missed dates.

[Notifications](../../src-tauri/src/automation/notify.rs) are opt-in. Quiet hours use the schedule’s zone, including overnight ranges, from the start minute up to the end minute. Suppressed messages are discarded. A generic update directs the user back to UAW. OS delivery is best effort. Review the durable Automations history regardless of notification permissions. The worker does not prompt for notification access or expose a new [Tauri capability](https://v2.tauri.app/security/capabilities/). As with [Tauri notifications](https://v2.tauri.app/plugin/notification/), verify Windows toasts in an installed build. Hardware and lock-screen delivery were not tested.

## Moving and removing the app

Open the moved or updated app once to reconcile its installed path. Registration rejects unrelated same-name files and tasks. If reconciliation fails, check Automations for platform guidance. Run now remains available without OS scheduling. A completed one-time schedule can leave an idle timer until the UI reconciles it. An idle worker never replays the result.

Before uninstalling, disable all schedules and wait for running work to finish or stop. Check any uncertain outcomes. Quit UAW and invoke the installed executable with `--remove-scheduler` under the same user. This removes UAW’s wake registration and leaves user data and history intact. It does not disable rules in the database. An enabled rule can register again on next startup. The 1.0 installer is outside this milestone.

## Repeat the isolated OS wake

Quit UAW completely. Run in a signed-in test session from the repository root with the normal debug target. Use the [ignored test](../../src-tauri/src/automation/scheduler/tests.rs) as a separate command. It checks that no UAW process is running. The test starts a synthetic loopback provider and creates a disposable profile and a single due schedule. It closes the desktop engine before requesting an OS wake. It checks the request, completed output and count after reopening, plus job cleanup. No personal credentials or persistent test registration are required.

```sh
cargo build --locked --manifest-path src-tauri/Cargo.toml --bin uaw
cargo test --locked --manifest-path src-tauri/Cargo.toml --lib automation::scheduler::tests::real_os_wake -- --ignored --exact
```

| Platform | Observations |
| --- | --- |
| macOS arm64, 24 December 2026 | Passed three times in the signed-in GUI domain with UAW fully quit. A temporary, uniquely named `LaunchOnlyOnce` job directly invoked the real debug binary with `--run-due` and `UAW_TEST_DATA_DIR`. The second and third passes used production registration and reconciled the same definition twice. Each pass left one completed occurrence after reopening. `launchctl print` reported the probe absent after cleanup, and `pgrep` found no residual UAW process. No file was installed in the user’s LaunchAgents directory. |
| Linux arm64, offline Debian test container | `systemd-analyze verify` accepted sample service and timer units with the same directives and a harmless executable. `systemctl --user` reported no bus. No actual OS wake was possible in this container. The [Linux job](../../.github/workflows/e2e.yml) runs the temporary `systemd-run --user` probe when a bus is available. |
| Windows | No local Windows session. The production registration script and [test wrapper](../../scripts/feasibility/scheduled-worker.ps1) passed PowerShell parser checks on macOS. The [Windows job](../../.github/workflows/keystore.yml) probes interactive runners. Only the isolated test task uses a PowerShell wrapper, to set the debug-only profile for a single wake. |

[Ubuntu](https://github.com/cstuncsik/unified-agentic-workspace/actions/runs/51627626558/job/159578912277) and [Windows](https://github.com/cstuncsik/unified-agentic-workspace/actions/runs/51627626510/job/159578823772) both ran and passed the actual wake and cleanup on 24 December 2026 at `8664675`. See [hosted evidence](VERIFICATION_0_9.md#hosted-evidence). A CI skip on a runner without a user session does not count as an actual wake. The temporary probes do not establish installed startup after reboot or successful OS notification delivery.

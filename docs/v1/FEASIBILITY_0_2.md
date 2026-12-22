# UAW 0.2 feasibility checks

These [roadmap](IMPLEMENTATION_ROADMAP.md) experiments live under [scripts/feasibility](../../scripts/feasibility/). They run separately from the app, normal test suites and bundle. No provider, repository or credential is needed. Node runs the test fixtures only.

## Observed on 22 December 2026

| Experiment | macOS 27.2.1 arm64 | Linux arm64, Debian 12 container | Windows |
| --- | --- | --- | --- |
| Wake with UAW quit | Passed. A one-shot launchd timer created a temporary marker in a signed-in session. | Unavailable. `systemd-run --user` reported “Failed to connect to bus: No medium found”. A signed-in desktop session remains to be tested. | PowerShell syntax checked only. Task Scheduler untested. |
| Isolated scripted preview | Five checks passed in a nonpersistent WKWebView without a native bridge. Tauri authorization remains unverified. | Five checks passed in a standalone WebKitGTK 2.50.6 MiniBrowser. In both the 0.1.8 and 0.2 Tauri apps the frame loaded but its script never replied. The probe reported a skip for each. | WebView2 untested. |
| Stop a process tree | Passed. Both the group leader and descendant exited. | Passed with both PIDs gone. | `taskkill /T` untested. |
| Local MCP tool | Passed. The stdio peer initialized, advertised `ping`, returned `pong` and exited cleanly. | Passed the same round trip. | Untested. |

## Repeat

Run from the repository root in a disposable development environment. The Windows probes need a Windows desktop. The Linux desktop probe needs a display and the same WebKit and driver packages as the [desktop suite](../../Dockerfile.e2e).

- **Scheduling** — Quit UAW completely. Run `node scripts/feasibility/scheduler.mjs` on macOS or Linux, or `powershell.exe -NoProfile -File scripts/feasibility/scheduler.ps1` on Windows. The probes check for UAW before and after a uniquely named, one-time marker task. They use the signed-in account and clean up the task and marker. The actual `--run-due` entry point stays idle in 0.2.
- **Process tree and MCP** — Run `node --test scripts/feasibility/processes.mjs`. Both fixtures run with a minimal environment. The tree is a private process group on POSIX. The MCP probe uses a purpose-built JSON-RPC stdio fixture with no external commands or network access.
- **macOS preview control** — Run `swift scripts/feasibility/preview.swift scripts/feasibility/preview.js`.
- **Linux and Windows app preview** — Build with `pnpm e2e:build`, then run `pnpm e2e --spec scripts/feasibility/preview.e2e.mjs` with `tauri-driver` installed. Use only the debug binary with its disposable WebDriver profile. A skipped test means the child did not respond and interactive isolation remains unproven.
- **Linux preview control** — Open an empty document in a disposable MiniBrowser session using WebKitWebDriver. Run [preview.js](../../scripts/feasibility/preview.js) followed by `await probePreview()` in that document. All five flags must be true.

## Decisions for later milestones

1. Keep scheduling unavailable where no per-user scheduler works. Recheck with UAW fully quit on each installed desktop before enabling it.
2. The preview child must have an opaque origin, no parent DOM or local storage access, no visible native bridge and no successful fetch. The fixture uses a data URL, so it contacts no external host. These checks do not establish that native command access is impossible. Keep the app CSP strict and use source view until a separate unprivileged renderer passes target-specific authorization and resource tests.
3. The process probe covers a cooperative group with one descendant. Verify detached children, escalation and Windows Job Objects before offering supervised execution. Keep unsupported agents out of restricted runs.
4. Keep unavailable tools disabled. Validate permissions, cancellation, timeouts and compatibility with independent MCP implementations before exposing real servers.

# Installing, updating and recovering UAW

[Get started](../../README.md#start-a-chat) · [Tested platforms](VERIFICATION_1_0.md) · [Release notes](RELEASE_NOTES_1_0.md)

**1.0 is under review.** No public 1.0 download is available from this work. GitHub’s current latest installer is for the old app. These instructions describe the intended installation of a verified package. Test builds use disposable signatures. Do not install them on your daily account.

## Install

Check that the release, architecture, verified publisher and SHA-256 digest match the approved release information. A matching digest detects a damaged download. It cannot authenticate a publisher on its own. If the operating system blocks installation, stop and check the publisher, signature and platform requirements. Keep system protections enabled.

| Target | Installation after release | Useful checks |
| --- | --- | --- |
| macOS, Apple silicon or Intel | Open the universal DMG. Drag UAW into Applications, eject the disk image and launch the installed copy. | Check Gatekeeper's publisher prompt. Avoid running from Downloads or the mounted image. |
| Windows x64 | Run the per-user setup executable under the account that will use UAW. Start from the Start menu. | Check Properties → Digital Signatures. WebView2 must be available. Let your administrator resolve blocked installations. |
| Linux x64, Debian package | In the download directory use `sudo apt install ./UAW_VERSION_amd64.deb` with the actual filename. Launch UAW as your own user. | The system needs WebKitGTK 4.1, GTK 3 and audio libraries. The desktop entry and `/usr/bin/uaw` belong to the package manager. |
| Linux x64, AppImage | Save the verified file to a permanent user-writable directory. Give that file execute permission and launch it there. | Check FUSE support, executable mount permissions and the distribution listed in the matrix. Avoid switching between the AppImage and Debian copies. |

Use one installed copy per user. Versions share an application identity. Installing can replace the previous executable. Keep its verified installer if you need the older interface. Open **Settings → Updates** and confirm the version and data location. A blank chat is expected after 0.1.8. A model provider or compatible server is needed to receive replies. Git, Node, an agent CLI, MCP, a microphone and OS scheduling are optional. UAW does not bundle a local model or the retired Claude SDK sidecar.

## Find your files

Open the folder shown in **Settings → Updates** in your file manager. Use Go to Folder on macOS, or enter the path in Explorer on Windows.

| System | App data root | Credential store |
| --- | --- | --- |
| macOS | `~/Library/Application Support/io.n8n.uaw` | Keychain |
| Windows | `%APPDATA%\io.n8n.uaw` | Credential Manager |
| Linux | `$XDG_DATA_HOME/io.n8n.uaw`, normally `~/.local/share/io.n8n.uaw` | A Secret Service provider in your signed-in session |

- Earlier data stays at the root, including `uaw.sqlite`, `config.json`, `worktrees/` and `transcripts/`. A custom legacy installation may use other locations. Its credential service is `io.n8n.uaw`. To inspect earlier work, use the original trusted version and its own data. Never rename an earlier database to `chat.sqlite`.
- The `v1/` subfolder holds `chat.sqlite`, the v1 `config.json`, and managed files and worktrees. Imported attachments and the retrieval index are in SQLite. A database copy alone misses settings and worktrees. V1 credentials use service `io.n8n.uaw.v1`. Appearance and the automatic check preference are stored separately in local webview storage.
- Chats, drafts, prompts, memory, tool calls, run history, file contents and schedule permissions are readable by someone with access to the profile. UAW does not encrypt them itself. Protect your OS account and use encrypted storage and backups. Avoid network shares or synchronizing live SQLite files between devices.

## Where your data goes

| Action | Identity and destination |
| --- | --- |
| Send or retry | The selected named account sends the prompt and reviewed context to its displayed endpoint. A local model server may forward requests. Review earlier messages, tool results, project files, memory and artifacts when switching. Exclude material, start a clean conversation or cancel. |
| Search, MCP and tools | A search integration receives the query. A remote MCP server receives the selected operation and arguments with its own credential. Local stdio servers and commands execute as your OS user. Inspect their location, arguments and environment. Tool results may be included in model requests. |
| Git and installed agents | The checkout, Git identity, installed CLI login and GitHub read token are separate from chat accounts. Visible PR status checks contact GitHub when connected. Opening a link uses the browser’s identity. A test script or installed agent can read files beyond a worktree and contact other services. |
| Dictation | Recording requires microphone permission. Discard before transcription to avoid an upload. **Stop and transcribe** sends audio to the configured speech endpoint, which may differ from the chat model. Edit or reject the transcript before adding it to a draft. Sending the draft is a separate action. |
| Background work | The local worker uses saved destinations, selected sources and granted tools. It can run while the desktop is fully quit. Notifications use generic text. Set quiet hours in the schedule’s time zone. |
| Updates | An enabled build contacts GitHub and its download infrastructure on manual check or if you opt in at startup. Network requests expose connection metadata such as the IP address. The update service receives no chats, provider keys or worktrees. |

Use the credential fields. Keep secrets out of ordinary settings, command arguments, prompts and reports. If a store is unavailable, unlock it in your signed-in desktop session and check the selected account. A background worker cannot ask for your password. If access is missing, check the last outcome before retrying. Revoke compromised credentials directly with the provider and replace them in UAW. Changing a provider URL requires a new trust decision.

Model, transcription, search, agent subscriptions and external services can each incur costs. Retries, children and scheduled runs can make additional requests. Token usage may be reported, estimated or unavailable. An unknown price does not mean a free request. The [limited hard cap](VERIFICATION_0_6.md#shared-limits) requires the supported model and endpoint with billable or uncontrolled integrations off. Set provider-side limits, plus time, request and concurrency limits. Stopping does not reverse charges.

### Choose an automation permission

| Mode | Before saving |
| --- | --- |
| Read-only | Default. Allow trusted inspection tools only. Check the server’s claims and what inspection can disclose. |
| Ask | Inspect the exact proposal when you return. An undecided request must wait. |
| Preapproved | Review the saved tool, resource and exact arguments. Exceptions pause. Commands, tests and commits still require review. |
| Unrestricted | Consent separately for this schedule on each save. Enabled integrations can act without further prompts, run code, change or delete files, access resources your user can access, send data and incur charges. A worktree offers no process isolation. |

Inspect the account, tools, context and permissions again after editing a schedule. **Stop** requests cancellation. Pause or disable future runs separately. Check local changes, remote systems and bills before any retry if the outcome is uncertain. See [execution and recovery](VERIFICATION_0_9.md#execution-and-recovery).

## Back up and restore

1. Pause schedules, review pending actions and wait for work to finish. Save unsent edits. In **Settings → Voice & shortcuts** choose **Quit UAW**. Closing the window can leave shortcuts active. Ensure no worker or terminal is writing.
2. Copy the whole app data root, including both versions and any SQLite `-wal` and `-shm` companions, to encrypted storage. Include linked repositories, Git metadata, uncommitted files, exports and custom locations separately. Keep the exact app version and installer with the backup. Credentials live outside that copy.
3. Restore with the app and workers stopped. Keep the damaged folder separately. Restore the complete matching snapshot at the same location under the same account. Keep schedules paused. Open a compatible build, confirm chats, files, drafts and checkouts and reconnect credentials if necessary.
4. Check automation history against actual external effects **before** resuming. Restoring an old snapshot can forget a later effect. Keep the scheduler disabled if uncertain. Re-enable only reviewed schedules.

## Update and recover

Choose **Settings → Updates**. Enabled releases offer manual checks and a channel-specific option to check on launch. Read the release notes, back up and choose **Install and restart**. Close terminals and finish pending reviews or postpone the update. Never approve an unwanted action to enable an upgrade. Windows setup may take over the restart. A Debian upgrade may need package-manager authorization. Confirm the new version, earlier history and scheduler status after reopening.

Preview builds accept newer 1.x release candidates. Stable builds accept newer stable 1.x versions. Moving between channels requires a deliberate compatible installation. Rehearsal and unconfigured builds show the inactive status. Use a verified installer for the same package format when manual installation is required.

- **Unavailable or interrupted download** — check connectivity and free space. Try a fresh check later. Your current installation should remain usable before replacement begins.
- **Verification failed** — stop. Check the channel, version and trusted release information. Never run the downloaded file directly or substitute another signature.
- **Installation or startup failed** — keep the data folder intact. Check disk space and OS trust messages. Reinstall the known-good matching version. If the older app cannot open a newer schema, restore its matching offline backup. Never delete migration records or combine database files from different backups.
- **Missing or duplicated effects** — inspect the run, checkout diff, provider activity and external service first. A partial response, failed worker or uncertain tool call is not proof that nothing happened. Reopening history does not dispatch it again.

## Remove UAW

Disable schedules in **Automations** and verify that the last registration disappears. Stop active work and check uncertain outcomes. Quit the app fully. Run the following as the same signed-in user, adjusting the installed path as needed. The cleanup command removes only the matching wake registration. It preserves data and does not disable rules in SQLite.

| Platform | Before deleting the installed copy |
| --- | --- |
| macOS | Run `/Applications/UAW.app/Contents/MacOS/uaw --remove-scheduler`. Check `~/Library/LaunchAgents/io.n8n.uaw.v1.wake.plist` and the signed-in launchd domain, then move the app to Trash. |
| Windows | Use Installed apps → UAW → Uninstall. Leave any remove-data checkbox clear. The per-user NSIS hook requests cleanup. For a manual retry use PowerShell `& "$env:LOCALAPPDATA\UAW\uaw.exe" --remove-scheduler`. Confirm your SID’s UAW task is absent in Task Scheduler. |
| Linux | Use `/usr/bin/uaw --remove-scheduler` or the permanent AppImage path with the same option. Check `systemctl --user status io.n8n.uaw.v1.wake.timer` and the companion service. Remove the Debian package with the package manager or delete the AppImage. |

If a move or removal leaves an entry, verify its owner and executable against the [per-user job names and formats](SCHEDULER_0_9.md). Reopen the intended copy, disable schedules and retry cleanup from that path. If the binary is gone, restore the trusted matching installer first. Never remove an unfamiliar task, plist or unit with a similar name. On a shared machine each user must clean up their own registration.

### Delete personal data separately

Archive keeps history. Chat deletion can leave forks, shared attachments, automation history, memories, exports and checkouts. Remove unwanted accounts, GitHub access and integrations in Settings while their credential stores are available. Delete unneeded memories and projects separately. Revoke outside tokens at the service. Use the checkout cleanup controls for clean managed worktrees and preserve unsaved work and branches.

For a full v1 reset, first verify the backup and remove owned schedules and credentials. With UAW stopped, move only `v1/` out of the root and verify a fresh start before erasing the saved copy. Check webview preferences and the OS store for remaining v1 entries. Deleting the entire parent also destroys legacy files and may destroy worktrees. A local deletion cannot remove provider records, independent CLI logins, backup copies or files sent elsewhere.

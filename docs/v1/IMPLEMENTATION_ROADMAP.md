# UAW 1.0 implementation roadmap

[Product requirements](PRD.md) · [Technical architecture](TECHNICAL_ARCHITECTURE.md)

**Status** — Planning only. The version numbers below are proposed increments. Each section ends with a demonstration that can be repeated before shipping. The 0.3 milestone is the first daily-use chat client. The full 1.0 target includes native coding tools, installed agents, nested delegation and background automations.

## 0.2 · Preserve the useful parts and establish the shell

**First implementation PR** — Start from the 0.1.8 baseline, capture the existing test results and introduce a fresh app-data profile. Launch into an empty conversation with the existing theme. Keep the old database, configuration, keychain and worktrees untouched. No live provider needed. Use the [0.2 kickoff prompt](START_0_2.md) in a new session.

1. Record the baseline for frontend type checking, Rust tests and existing desktop smoke tests. Verify the [keychain workflow](../../.github/workflows/keystore.yml) actually runs both ignored probes separately. Its bare test names combined with `--exact` may match zero module-qualified tests.
2. Separate the engine from Tauri initialization. Add a new migration series, shared profile resolution, an isolated test directory and a headless invocation that performs no scheduled work yet.
3. Build the sidebar, empty chat, composer, right panel and Settings using `@relements/core`. Keep the agent executable and terminal configuration added in 0.1.8. Verify dark and light themes and keyboard access.
4. Remove mandatory repository selection, automatic coding checks and review triggers from startup and replay. Retire obsolete board and dispatch screens after preserving reusable Git, PTY, configuration, diff and artifact tests.

**Prove the risky parts early** — On each target OS, launch a harmless scheduled task with the GUI quit, test isolation of an untrusted preview, stop a dummy process tree and probe a local MCP tool. Record unsupported combinations and fallbacks before relying on them in the UI.

**Demo** — Launch beside a populated 0.1 installation. Switch themes and restart. Verify no legacy files changed, no command ran and the shell opens on a machine without Node, Git or agent CLIs.

## 0.3 · Multi-provider chat

1. Add named accounts, endpoint configuration, OS keychain storage, connection testing, model discovery and manual selection. Port the existing provider UI without its worktree dependency.
2. Build one complete streaming conversation against a deterministic fake provider, then integrate Anthropic, OpenAI, Ollama, LM Studio and a custom OpenAI-compatible endpoint. Keep cancellation, partial messages, errors and retries consistent across adapters.
3. Persist message parts, streaming checkpoints, provider attribution, usage and price estimates. Add rendering, copy, editing, regeneration, reasoning controls and model capability checks.
4. Add destination review before cross-provider context transfer. Test invalid keys, locked credentials, missing models and connection loss. Keep prompts and credentials out of diagnostic logs by default.

**Demo** — Begin a chat with Anthropic, stop a response, resume after restart, switch to OpenAI and then a local model. Cancel a transfer and verify no request was sent. Disconnect the network and finish a turn using a local-only server. Confirm a failed API key never activates a logged-in CLI.

## 0.4 · Conversation tree and searchable history

1. Add title generation, rename, star, archive, delete, search and keyboard navigation. Save expansion, selection and per-chat drafts.
2. Support independent child conversations and forks at a chosen message. Persist explicit parent links and immutable history prefixes. Prevent cycles. Design the storage for delegated runs now.
3. Add breadcrumbs, collapsed-branch activity, scoped stop actions and a way to return a child's result to its parent. Keep independent chats available when their parent is archived.

**Demo** — Create five nested levels, fork a middle message, switch models in the fork and edit the original. Verify that the fork retains its original context. Collapse a parent, restart, search for a grandchild and reveal its path.

## 0.5 · Projects, attachments and memory

1. Add project instructions, reusable prompts, attachment ingestion and a context inspector. Include selected file contents directly first. Make limits and unsupported formats visible.
2. Add incremental local indexing, retrieval with file and page references, and reindexing when sources change. Keep documents scoped to their owner.
3. Add opt-in personal and project memories with review, edit and deletion. Provide temporary chat. Extend destination review to project files, retrieved passages and memory.

**Demo** — Ask about a PDF, replace it, then remove it. Verify subsequent answers cannot retrieve stale passages. Check that a second project and a temporary chat cannot access the first project's memory. Test an image with a text-only model.

## 0.6 · Tools, configurable MCP and delegation

1. Implement policy evaluation, tool-call history, pending approvals and redaction in Rust. Add web search with source links and explicit provider selection. Add time, spend, concurrency and automatic delegation limits.
2. Connect arbitrary user-configured stdio and Streamable HTTP MCP servers. Implement secrets, supported authorization flows, tool discovery, enablement, connection tests, execution and cancellation. Validate changes to tool definitions before reusing grants.
3. Add model-initiated child runs to the existing tree. Support different providers, result handoff and parallel tasks. Preserve a clear permission and budget trail from each child to its parent.

**Demo** — A parent delegates two research tasks. One child asks for a tool outside its allowance, the other returns cited findings. Deny the tool, inspect each thread and cancel a running grandchild. Check that descendants cannot expand permissions or silently change provider.

## 0.7 · Git, pull requests and coding agents

1. Restore repository attachment, branch selection, worktree creation and diffs under projects and conversations. Import existing checkouts. Add cross-process writer coordination and explicit cleanup.
2. Add GitHub connection and PR lookup by repository and branch, manual association and caching. Show accessible status icons alongside conversation titles. Support hover, keyboard focus and opening the PR in the default browser. Refresh checks and reviews independently.
3. Add native tools to read and patch files, run commands, test and commit with approvals. Reuse installed Claude Code, Codex and Gemini terminals. Add structured adapters where supported and allow configuration of other executables. Show the effective login, capabilities and restrictions.
4. Extend delegation to coding tasks. Allow multiple independent worktrees and serialize writes to a shared one. Stop child processes reliably on macOS, Windows and Linux.

**Demo** — Attach a repository, create a worktree and open a child that shares it. Run a native edit and delegate separate work to an installed agent. Check the diff, run tests and commit. Verify a second writer waits, opening history does not rerun tests, and archiving both chats leaves the worktree intact. Simulate draft, open, closed, merged and offline PRs.

## 0.8 · Interactive artifacts

1. Move the existing Markdown editor into the contextual side panel. Add message links, editable source, immutable versions, comparison, restore, copy and export.
2. Support HTML, React, SVG and Mermaid previews with local dependencies and a restricted renderer. Show errors and unsupported dependencies alongside source.
3. Test rendering across desktop webviews. Keep drafts recoverable after a preview crash and a concurrent model revision.

**Demo** — Generate a React dashboard, revise it using a different model, restore an earlier version and export it. Verify a preview has no application command, keychain, filesystem, tool or default network access. Confirm slow or broken previews can be stopped without losing the conversation.

## 0.9 · Background automations and desktop shortcuts

1. Build a schedule editor with prompt, context, tools, provider or agent, time zone, recurrence, result destination, notifications, budgets and run history. Provide read-only, ask, preapproved and unrestricted modes. Require deliberate opt-in to unrestricted execution per automation.
2. Register per-user OS scheduling. Run the shared engine through the headless entry point. Persist due claims, missed-run handling, pending approvals, heartbeat, stop requests and crash recovery. Allow users to pause, run now, retry or disable a schedule.
3. Implement voice input, transcription review, configurable global shortcut and quick chat. Keep quick chat in the same history. Make the distinction between a closed window and a fully quit app clear for shortcut availability.

**Demo** — Quit UAW fully. Run a scheduled briefing and reopen its result. Race two scheduler invocations against an open GUI and verify one claim. Test sleep, restart, daylight-saving transitions, locked keychain, offline server and a crash after an external action. Verify a pending approval does not proceed by itself. Exercise unrestricted execution with a harmless fixture in a disposable directory and confirm the user can stop it.

## 1.0 · Open-source release

- Publish the MIT license with confirmed copyright attribution, third-party notices, contributor instructions and a guide to credentials, data storage, permission modes and recovery. Explain potential API costs and the scope of unrestricted execution.
- Reuse universal macOS DMG, Windows x64 installer and Linux x64 AppImage and Debian packaging. Validate platform signing, macOS notarization, updater signatures, checksums, provenance and release notes separately.
- Test a clean install, upgrade from 0.1.8, upgrade between previews, failed update, uninstall and scheduler cleanup. Verify release channels, application identifiers and keychain namespaces before publishing.
- Run keyboard, screen-reader, contrast, scaling, localization readiness and long-history performance checks. Verify error states and permission prompts on all supported platforms.

**Release gate** — Repeat the four user journeys in the [PRD](PRD.md#what-should-feel-effortless) on installed builds. Require clear outcomes for missing optional tools, interrupted runs and unavailable credentials. Confirm existing users can still locate their legacy data. Ship only when the documented capability matrix matches the tested builds.

## Verification throughout development

Use Rust unit and integration tests for migrations, provider normalization, permission decisions, context boundaries, run recovery, process cleanup and scheduling. Use Vue component tests for the composer, conversation tree, settings and artifact controls. Extend the existing [desktop end-to-end suite](../../e2e/specs) with temporary repositories, scripted model streams, fake CLI processes, test MCP servers and a controllable clock. Keep paid API calls, real user credentials and external writes out of ordinary CI. Run optional live compatibility checks against dedicated test accounts before releases.

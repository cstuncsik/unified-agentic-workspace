# UAW · Unified Agentic Workspace

**0.9 development preview** · [Product requirements](docs/v1/PRD.md) · [Technical architecture](docs/v1/TECHNICAL_ARCHITECTURE.md) · [Implementation roadmap](docs/v1/IMPLEMENTATION_ROADMAP.md) · [Verification](docs/v1/VERIFICATION_0_9.md)

UAW is a desktop chat client for Anthropic Messages, OpenAI Responses, Ollama, LM Studio and custom OpenAI-compatible servers. Open the app without a provider key, repository, Git, Node or agent CLI. Type a draft locally or resume a saved chat from Recents.

## Start a chat

1. Choose **Connect a provider** or open **Settings → Providers**. Give the account a name. Check the API base URL, including the version path (usually `/v1`). Use HTTPS for public endpoints. HTTP on a local network is unencrypted. A local server may forward requests elsewhere.
2. Enter a key for Anthropic or OpenAI. Other servers can use a key or run without one. Save the account, then choose **Test & refresh models**. This reads the model catalog without generating a reply. If discovery is unavailable, edit the account and enter model IDs manually.
3. Pick the model and account in the composer. Reasoning options appear for supported models. Send with Enter or add a line with Shift+Enter. **Stop response** preserves partial text. Each chat saves its draft locally, including the selected destination. Reopening a saved conversation never resends a request.
4. Switch destinations in the same conversation. Review the endpoint, new prompt and earlier messages. Uncheck any messages to leave them out of this continuation, send only the prompt in a new chat, or cancel. Excluded messages remain visible locally. The app checks again after account edits, including key rotation.
5. Edit a prompt, retry an interrupted reply or regenerate a completed reply to create a variant. The arrows beside the response reopen older variants and their continuations. Each attempt retains its original account and model, even after account removal. Sending again may incur a charge.

Expand a reply’s token count for the input, output and dated cost estimate. Chat details totals all attempts made in this chat, excluding inherited turns. Unknown prices stay unavailable. See [verification and limitations](docs/v1/VERIFICATION_0_3.md) for the estimation method and request limits.

## Choose what the model sees

- **Projects** group chats, instructions and shared files. Create one in the sidebar or move a chat using its **…** menu. A new child or fork starts in the same project. Moving one chat leaves its relatives where they are. Deleting a project detaches all its chats and removes shared context.
- **Reusable prompts** in the composer insert editable text into the current draft. UAW never appends the rest of your prompt library to a request.
- **Attach files** with the paperclip, paste or drop. Add files in project settings to share them across that project. Each file can be up to 8 MiB. Small UTF-8 text, Markdown and source files go into the request directly. For larger text and text-based PDFs, use specific terms in your question to find passages locally. UAW shows their lines or page numbers. Still PNG and JPEG images require a supported vision model.
- **Chat details → Context** shows the proposed request, destination, exclusions and budget. UAW checks 128 KiB of UTF-8 text and 8 MiB of images per request. Provider limits can differ. Review the selected items before sending files, project instructions or memories. Unchecking content keeps it out of later turns in that chat and its forks. **Send in new chat** sends just the new prompt.
- **Chat details → Memory** lets you enable personal and project memory separately. Write your own entry or review and edit a reply before saving it. Disable a scope to keep entries locally without using them, or delete individual entries. **Temporary chat** keeps local history and skips all memory reads and writes.

Files are imported copies. Use **Replace** to update one. Replacement and removal retire the previous passages immediately, even if extraction fails. Earlier replies can still quote those passages. Sent chat attachments stay on disk while referenced by a message or fork. Deleting a source chat leaves its forks intact.

## Create and revise artifacts

Choose **Artifacts → New artifact** for a blank document or **Create artifact from response** under a completed reply. The panel lists this chat’s work. Return to **Source** to edit. UAW saves drafts separately, including when you close the panel or switch chats. **Save version** keeps a permanent snapshot. **Version history** opens saved copies for comparison, restore or export. Restore appends a version and keeps your draft.

**Preview** supports Markdown, code, HTML, React, SVG and Mermaid. React components can import the bundled React and ReactDOM. Use a default export, or define `App`. The isolated runtime supports local click handlers, text, shapes and a subset of styles. It has no network, app bridge or real browser document. Stop or restart without changing the source. Inspect exported files before running them outside UAW, where these protections no longer apply.

**Revise in chat** attaches the indicated saved version to one request. Select a model and review the exact destination and included source. Uncheck the artifact to send without it. Concurrent edits stay separate until you choose a version. A message link or fork always opens the version attached to that message. See [the walkthrough, screenshots and limits](docs/v1/VERIFICATION_0_8.md).

## Use tools and delegate research

Tools start off. Open **Settings → Tools → Add connection** to configure search or an MCP server. Ordinary chat and local file and history search need no connection here.

- **Web search** supports a SearXNG `/search` endpoint with JSON enabled or Brave Search with a subscription key. Each query goes to the selected service after review, even when the model is local. Results include links to the original pages. Opening a link visits that site in your browser.
- **MCP over Streamable HTTP** accepts an HTTPS endpoint or loopback HTTP and an optional bearer token. Use the keychain field for credentials. Interactive sign-in is unavailable.
- **Local stdio** takes an absolute executable path, one literal argument per line and explicit environment variables. Map a secret to a named variable separately. Only trust programs and arguments you have checked. Testing starts the program with your OS permissions. UAW checks the executable and file arguments before subsequent launches. It cannot sandbox a server or verify all its dependencies.

Choose **Test & discover** on an MCP connection. Select a project or standalone chats. Each tool starts **Off**. **Ask every time** lets you inspect the actual arguments before dispatch. **Read-only** allows automatic inspection only when you trust the server's read-only declaration. **Preapproved** takes an exact JSON object and asks for other inputs. Changing a connection or its discovered definitions clears its grants.

Open **Tools and limits** in the composer for the next message. Select search, enabled MCP tools or **Allow delegation**. Review the destination and content. Each delegated task needs approval for its goal, selected text, account, model and subset of tools. Returning findings across accounts or endpoints also needs review. Open a child from the activity tree to inspect its work or stop it and its active descendants. Independent chats and sibling tasks can continue.

Time, model requests, concurrency, child count and depth are shared across the run. A hard USD cap is available for `gpt-4o-mini` at the standard OpenAI endpoint with search, MCP, command execution and installed agents off. UAW reserves a full request before sending. See the [pricing assumptions and limits](docs/v1/VERIFICATION_0_6.md#shared-limits). Stopping cannot undo work already dispatched. Check any uncertain outcome at the destination before retrying.

## Work on code

1. Open **Git** in the chat header. Attach the absolute path to a local checkout. Select an existing checkout or choose a base branch and create a worktree. A project can set a default checkout for new chats. A child or fork starts with the parent’s checkout.
2. Choose **Tools and limits → Coding tools** for one send. Start with inspection, add patches and commits, or allow proposals for commands and tests. Every action needs your approval. The project can limit access further. Review the exact arguments, changes and destination. Commands and tests run with your OS privileges and can reach the network and files beyond the worktree.
3. Use **Show diff** to inspect local changes. Commits require a repository-local Git name and email, a named branch and unstaged text files. UAW uses the reviewed contents, disables hooks and signing, and leaves unrelated staging intact. If an approval goes stale, inspect the new state and request a new proposal.
4. Configure executables in **Settings → General**. Check capabilities under **Git → Installed agents** before opening a manual terminal. It uses the CLI’s own identity. A terminal can invoke user or repository configuration and tools. Close it with **Stop terminal**. Hiding the panel leaves it running.
5. To delegate, enable delegation and review the proposed goal, checkout, context and tools. Use a model with native tools for edits. The [restricted local adapter](docs/v1/VERIFICATION_0_7.md#installed-agents) accepts one text request. Third-party CLIs without enforceable limits remain manual.
6. For PR status, connect **Settings → GitHub** with a read token. This lets UAW look up repositories and branches for visible chats. Paste a GitHub.com PR link in the Git panel if lookup is ambiguous. Hover or focus the sidebar icon to inspect cached details, then activate it to visit GitHub.

Archiving, moving or deleting a chat or project leaves branches and checkout directories intact. **Cleanup and recovery** can remove an unreferenced clean UAW worktree. If a previous writer’s exit is uncertain, verify that its processes stopped and inspect local changes before recovering write access.

## Find and branch conversations

Use **Search chats** to find a title or message, including archived chats and earlier variants. Opening a match reveals the path in Recents. Select an ancestor in the header to go back. On long paths, the ellipsis opens the full list.

- Open a chat’s **…** menu to rename, star, archive, restore or delete it. Titles come from the first prompt on this device. Starring adds a shortcut. Archiving hides just that chat. Delete detaches its children and keeps copies in forks and other drafts.
- Choose **New child chat** for a separate history. Use the fork icon beside a prompt or reply to copy the visible history through that exact message. Inherited text is read-only and prior exclusions still apply.
- Switch chats while a response runs. A collapsed branch shows activity. **Stop response** stops the selected run and work it delegated. Manually created children stay independent. Use **Return to parent** on a child reply to append that text to the parent’s draft. Sending requires review.

| Action | macOS | Windows and Linux |
| --- | --- | --- |
| New chat | ⌘N | Ctrl+N |
| Search chats | ⌘K | Ctrl+K |
| Navigate history | ↑ and ↓ move, ← and → collapse or expand, Enter opens | Same |
| Open chat actions | Shift+F10 on a chat | Same |
| Toggle sidebar | ⌘B | Ctrl+B |
| Chat details | ⌘. | Ctrl+. |
| Settings | ⌘, | Ctrl+, |
| Resize a docked pane | Focus its divider and use the arrow keys, Home or End | Same |
| Close a dialog or drawer | Esc | Esc |

## Schedule a weekday briefing

1. Open **Automations** in the sidebar. Name the briefing, write a prompt and pick weekdays, a local time and an IANA time zone. Choose how to handle missed runs and whether to receive generic notifications.
2. Pick a destination, source chat, tools and limits. Save results to a new chat or append to a specific chat. Check the endpoint and select just the sources for this task. Changes to approved inputs can require another review.
3. Start with **Read-only** for inspection. **Ask** saves each proposal for an explicit decision. **Preapproved** allows matching rules and pauses on exceptions. Commands, tests and commits still need individual review in this mode. **Unrestricted** allows enabled tools to act without approval using your OS permissions. They can change files, affect external services and incur charges. It requires separate consent on every save.
4. Check scheduling status before quitting. The signed-in computer runs the task locally when available. The default combines missed runs into one catch-up. Pausing or disabling stops outstanding work and skips paused times. Use **Run now** to run manually. Open the result chat to continue it. If the outcome is uncertain, check for external effects before retrying.

See [OS support, moves and uninstall cleanup](docs/v1/SCHEDULER_0_9.md). Scheduling is optional. A computer that’s off cannot run a briefing.

## Dictate in quick chat

In **Settings → Voice & shortcuts**, choose a separate transcription endpoint and speech model. Review that destination even if the chat model is local. Enable a global shortcut or open quick chat from the header. Start recording, then discard or choose **Stop and transcribe**. Review and edit the text before adding it to the draft. Sending is a separate action. **Open in main window** keeps the same conversation and live reply.

With a registered shortcut, Close minimizes the window. **Quit UAW** exits and the shortcut becomes inactive until the next launch. Linux global shortcuts require X11. See [desktop support and privacy](docs/v1/DESKTOP_0_9.md).

## Local data

UAW creates `v1/` under the OS app-data directory for `io.n8n.uaw`. The shell starts fresh and leaves 0.1 data in place. The [engine](src-tauri/src/engine.rs) resolves `chat.sqlite`, `config.json`, attachments, transcripts and worktrees there. The [chat migrations](src-tauri/src/db/chat/) have their own history. Credentials have a separate `io.n8n.uaw.v1` service name. No keychain access is needed to start the shell.

SQLite stores chats, drafts, fork snapshots, partial output, prompts, memories, file bytes, the local full-text index, connection settings, permission rules, checkout paths, PR summaries, reviewed changes and tool history without application-level encryption. Keep private values out of arguments and ordinary environment variables. Only one desktop process can write a profile at a time. API keys use the OS keychain. Changing a model endpoint requires explicit confirmation to reuse a stored key. Removing an account deletes its stored key and model catalog while preserving conversations. Installed CLI logins are never used for chat.

Schedules, permission choices, approval decisions, run results and desktop preferences also live in the local database. Deleting a conversation leaves automation history intact. Voice recordings stay in memory until discarded or transcribed. The app does not save audio to disk.

Appearance applies immediately. **Save changes** writes executable paths, one argument per line and terminal font size. Saving preserves hand-edited `terminal.theme` colors and unknown fields. The old configuration remains separate.

## Development

Use Node 22.13 or later, the pnpm version in [package.json](package.json), Rust and the [Tauri platform prerequisites](https://tauri.app/start/prerequisites/). On Linux add ALSA development headers (`libasound2-dev` on Debian and Ubuntu).

```sh
pnpm install --frozen-lockfile
pnpm tauri dev
pnpm typecheck
pnpm e2e:typecheck
pnpm test
pnpm build
cargo test --locked --manifest-path src-tauri/Cargo.toml
pnpm e2e:docker
```

The debug application accepts an absolute `UAW_TEST_DATA_DIR` as the parent of a disposable `v1/` directory. Isolated profiles use a file-backed keystore for dummy values only. Release binaries ignore the override. The [WebDriver harness](wdio.conf.ts) isolates webview storage too. `uaw --run-due` runs the shared engine without the GUI. A missing database is a no-op. Use an isolated debug profile for manual tests.

[Feasibility probes](docs/v1/FEASIBILITY_0_2.md) run separately from the application. The previous SDK sidecar is excluded from normal builds. Publishing, tagging and preview update feeds are separate work.

<details>
<summary>Historical 0.1 brief and design references</summary>

UAW is a local desktop workspace for research, planning, documentation, coding agents, git worktrees, automations, and review-first development.

The product goal is to bridge two workflows that are usually split across separate tools:

```txt
Research / planning / documentation
+
Parallel agentic coding / review / shipping
```

## Product Thesis

Each workspace should behave like a complete agent environment with its own:

- sessions
- projects
- sources
- skills
- automations
- policies
- artifacts
- repositories
- reviews

The core workflow:

```txt
Idea
-> research
-> spec
-> dispatch to coding sessions
-> isolated worktrees
-> automated review
-> accept / discard
-> update docs
```

## Start Here

- [Start Here](docs/START_HERE.md)
- [Product Requirements Document](docs/PRD.md)
- [Technical Architecture](docs/TECHNICAL_ARCHITECTURE.md)
- [Implementation Roadmap](docs/IMPLEMENTATION_ROADMAP.md)

## Initial Build Strategy

Start with the first useful vertical slice:

```txt
Create workspace
-> attach local repo
-> create code project
-> start coding session
-> create git worktree
-> collect diff
-> create review
-> accept / discard
```

Avoid building the connector marketplace, plugin system, complex RAG, cloud sync, or team features before this core loop works.

## Recommended Initial Stack

- Desktop shell: Tauri
- Frontend: Vue 3 + TypeScript
- Backend: Rust sidecar through Tauri commands
- Storage: SQLite
- Secrets: OS keychain
- Git operations: git CLI
- Agent execution: adapter interface, starting with manual/Codex/Claude Code adapter
- Model providers: Anthropic, OpenAI, Google AI Studio, plus subscription-OAuth flows (Claude Max, ChatGPT Plus, GitHub Copilot)

### Why Tauri, not Electron

The frontend is intentionally thin: lists, forms, a markdown editor, a diff viewer, and a status board. That work does not justify shipping a full Chromium runtime per app instance.

Tauri is preferred because:

- Smaller binaries and lower memory than Electron.
- Rust backend is a better fit for filesystem, git CLI, PTY/process management, and OS keychain access.
- Process and permission boundaries are cleaner without a Node runtime hosting the app shell.
- Long-running agents, worktrees, and git operations belong in a backend service, not the renderer.

Reference products like [Craft Agents](https://github.com/craft-ai-agents/craft-agents-oss) ship on Electron + Bun + TypeScript end-to-end. UAW deliberately splits along the OS boundary instead.

## Reference Products

- [Craft Agents (OSS)](https://github.com/craft-ai-agents/craft-agents-oss) — closest existing product to UAW. Multi-provider, MCP sources, skills, automations, permission modes, multi-file diff. Validates the shape of the product. Differentiates from UAW on stack (Electron) and emphasis (document-centric vs worktree/review-centric).

The original setup and provider instructions are available in the [0.1.8 README](https://github.com/cstuncsik/unified-agentic-workspace/blob/v0.1.8/README.md).

</details>

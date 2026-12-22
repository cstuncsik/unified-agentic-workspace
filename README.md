# UAW · Unified Agentic Workspace

**0.2 development preview** · [Product requirements](docs/v1/PRD.md) · [Technical architecture](docs/v1/TECHNICAL_ARCHITECTURE.md) · [Implementation roadmap](docs/v1/IMPLEMENTATION_ROADMAP.md) · [Verification](docs/v1/VERIFICATION_0_2.md)

UAW opens directly to an empty conversation. Type a local draft, try a prompt starter, or open Chat details to see the word count and shortcuts. Closing the window clears the draft. Provider connections, sending and saved messages start in 0.3. Search, projects, artifacts and automations are reserved for later milestones.

The installed shell needs no provider key, repository, Git, Node or agent CLI. Settings lets you change appearance and configure Claude Code, Codex, Gemini and terminal font size without launching anything.

| Action | macOS | Windows and Linux |
| --- | --- | --- |
| New chat | ⌘N | Ctrl+N |
| Toggle sidebar | ⌘B | Ctrl+B |
| Chat details | ⌘. | Ctrl+. |
| Settings | ⌘, | Ctrl+, |
| Resize a docked pane | Focus its divider and use the arrow keys, Home or End | Same |
| Close a dialog or drawer | Esc | Esc |

## Local data

UAW creates `v1/` under the OS app-data directory for `io.n8n.uaw`. The shell starts fresh and leaves 0.1 data in place. The [engine](src-tauri/src/engine.rs) resolves `chat.sqlite`, `config.json`, attachments, transcripts and worktrees there. The [chat migrations](src-tauri/src/db/chat/) have their own history. Credentials have a separate `io.n8n.uaw.v1` service name. No keychain access is needed to start the shell.

Appearance applies immediately. **Save changes** writes executable paths, one argument per line and terminal font size. Saving preserves hand-edited `terminal.theme` colors and unknown fields. The old configuration remains separate.

## Development

Use Node 22.13 or later, the pnpm version in [package.json](package.json), Rust and the [Tauri platform prerequisites](https://tauri.app/start/prerequisites/).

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

The debug application accepts an absolute `UAW_TEST_DATA_DIR` as the parent of a disposable `v1/` directory. Isolated profiles use a file-backed keystore for dummy values only. Release binaries ignore the override. The [WebDriver harness](wdio.conf.ts) isolates webview storage too. `uaw --run-due` exits immediately without opening the GUI or touching the profile.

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

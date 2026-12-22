# UAW 1.0 technical architecture

[Product requirements](PRD.md) · [Implementation roadmap](IMPLEMENTATION_ROADMAP.md)

The product decisions are recorded in the PRD. Module names, storage layout, operational defaults and the delivery sequence below are proposed engineering choices. Validate the highest-risk ones before expanding the UI.

## One execution engine, two entry points

Keep Tauri 2, Vue 3, TypeScript, Pinia, `@relements/core`, Rust and SQLite. Extract a Rust library that can run without a window or a Tauri app handle. Keep Vue responsible for rendering, editing drafts and requesting actions. The engine owns history, context assembly, execution, permissions and cancellation.

```text
Main window / quick chat                 Per-user OS scheduler
          |                                       |
   Tauri commands                         uaw --run-due
          |                                       |
          +------------ Rust engine --------------+
                             |
               Conversation and run management
                /            |               \
     Context and memory    Policy         Durable events
              |              |                  |
       Local retrieval   Tool execution    SQLite + files
                          /    |    \
                  Native Git   MCP   Installed agents
```

Provider clients stream responses to the engine. They receive a selected context and tool schemas and may propose calls. Only the engine can dispatch a call. The UI subscribes to run events, loads durable history on reconnect and can request cancellation. Replaying history never triggers a test, commit, model request or external action.

## Reuse the working parts

The implementation baseline is 0.1.8, which includes a Settings form and guarded configuration writes. Preserve historical migrations and release tags.

| Existing code | Keep and adapt | Change |
| --- | --- | --- |
| [Desktop entry](../../src-tauri/src/lib.rs), [app shell](../../src/App.vue), [theme](../../src/theme.ts) | Tauri initialization, Vue stores, themes, dialogs, notifications | Route the worker before GUI initialization. Replace inbox and board navigation with a conversation tree. |
| [Database](../../src-tauri/src/db/mod.rs), [keychain](../../src-tauri/src/services/keystore/mod.rs), [accounts](../../src-tauri/src/commands/provider_accounts.rs) | Transactional migrations, secret references, account rollback on failure | Use a fresh database and separate credential namespace. Bind credentials to the configured endpoint. |
| [Model cache](../../src/stores/accountModels.ts), [provider form](../../src/components/ProvidersView.vue) | Connection UI and cached model lists | Move discovery out of coding sessions. Cache by account and endpoint revision. Add refresh, key rotation and manual model entry. |
| [Artifacts](../../src/components/ArtifactsView.vue), [Markdown](../../src/utils/markdown.ts) | Editing, dirty-state checks, sanitized Markdown | Detach coding dispatch. Add typed revisions, message links and isolated previews. |
| [Git](../../src-tauri/src/services/git.rs), [branches](../../src/composables/useRepositoryBranches.ts) | Repository validation, status, worktrees, diffs and branch selection | Discover existing checkouts, add PR associations and replace automatic cleanup with explicit removal. |
| [PTY](../../src-tauri/src/services/agent/pty.rs), [terminal](../../src/components/TerminalTab.vue), [config](../../src-tauri/src/services/config.rs) | Interactive terminals, executable discovery, argument lists, font settings | Separate supervised runs from manual terminals. Negotiate capabilities for each adapter. |
| [Release workflow](../../.github/workflows/release.yml), [updater](../../src/composables/useUpdater.ts) | Installer matrix, signed update artifacts, checksums, provenance | Remove mandatory Claude SDK packaging, separate preview releases and test scheduler registration after upgrades. |

The current SDK sidecar handles one Claude-specific coding goal. Preserve useful lifecycle tests and retire it from the default bundle. Remove the completion-to-review and check-on-replay paths. Keep on-demand diffs and tests. Ordinary chat must work without Git, Node, installed agents or an MCP server.

## Storage and ownership

Use a new versioned app-data directory with `chat.sqlite`, attachment storage and an independent migration series. Leave `uaw.sqlite`, existing worktrees, config and keychain entries intact. Start with one implicit local profile. Give previews a separate updater channel so legacy users cannot accidentally install the rewrite.

| Record | Ownership and invariants |
| --- | --- |
| Project | Optional chat grouping. Owns instructions, knowledge and tool defaults. Removing a project offers to detach its chats. |
| Conversation | Has optional project, parent, fork point and checkout references. Persist relation kind, title, starred and archived state. Disallow cycles. The conversation tree outlives individual runs. |
| Message and content parts | Immutable ordered text, files, tool calls, tool results and artifact references. Retain author, source model, provider label and completion state even after account deletion. Use predecessor and variant references for edits and retries. |
| Run and event | One execution attempt with conversation, optional parent run, initiating actor, selected engine, context manifest, policy revision, usage and status. Order events by run and sequence number. |
| Accounts, agents and MCP servers | Store configuration and secret references. Never persist provider keys or authorization headers in the database, event stream, IPC responses or logs. |
| Source, passage and memory | Versioned source with ownership, extraction state, content hash and page or line references. Each memory has a scope, provenance and deletion path. |
| Artifact and revision | Stable artifact ID, typed immutable revisions, originating message and optional base revision. Detect concurrent edits before replacing the selected revision. |
| Repository, checkout and PR | A repository can have many checkouts. A checkout can have many conversations. Track ownership, canonical paths and live branch. Key a PR by host, repository and number. |
| Schedule, occurrence and grant | Persist the recurrence, time zone, next deadline, selected inputs and policy. Uniquely claim each scheduled instant. Record approvals and outcomes separately from the conversation. |

Forking snapshots the visible message prefix through a chosen turn. Share immutable attachment blobs with reference tracking. Deleting a parent cannot silently delete a child's source material. Explain retained copies when deleting shared data. Keep project removal, chat archival, account deletion and checkout cleanup independent.

Use short transactions and a busy timeout. Test [SQLite WAL](https://www.sqlite.org/wal.html) with one connection per process on local disk. Serialize migrations across processes and check the schema version before claiming work. Never hold a write transaction across network, keychain or child-process calls. Serialize writes to the same active turn. A scheduled reply to a busy chat waits or starts a separate result thread according to its configuration.

## Chat execution

1. Resolve the selected account, endpoint, model capabilities, project, memory scope and policy in Rust. Connect to [Anthropic Messages](https://platform.claude.com/docs/en/build-with-claude/streaming), [OpenAI Responses](https://developers.openai.com/api/docs/guides/streaming-responses) or an OpenAI-compatible chat endpoint. Provide presets for [Ollama](https://docs.ollama.com/api/openai-compatibility) and [LM Studio](https://lmstudio.ai/docs/developer/openai-compat).
2. Assemble a bounded context from instructions, selected history, attachments, referenced artifacts, memory and retrieved passages. Record the sources and destination. Confirm sharing when a provider, account or endpoint changes. Never reuse a key on an edited host without reconfirmation. Keep local-only requests from silently falling back to cloud services.
3. Map the common message format to the destination. Preserve complete tool call and result pairs. Exclude provider-private state and hidden reasoning from cross-provider history. Surface incompatible attachments or context limits before sending. Do not forward internal provider IDs as portable history.
4. Persist the user's turn and a pending run, then normalize streaming deltas, tool requests, citations, usage, errors and completion. Buffer UI updates and checkpoint partial output on the run. Seal the response as an immutable message on completion, interruption or stop. A retry creates a sibling variant. Never silently retry a billed or side-effecting action.
5. Execute authorized tools, append their results and resume the model loop within limits. Persist each invocation and its outcome. Compute cost from reported usage and a dated price table when available. Surface unknown pricing without inventing a zero.

Route search, speech transcription and optional embeddings through explicit integrations. Prefer local extraction and indexing. Begin with direct file inclusion, then add incremental passage indexing and local retrieval with citations. Keep indexing and memory partitioned by scope. Invalidate removed or superseded chunks before serving another query. Test temporary chat, offline models and disabled memory independently.

## Native tools, MCP and installed agents

Use three distinct execution paths. A saved model key, a connected tool and an installed agent represent different identities and permissions.

- **Native tools** expose file reads, patches, diffs, commands, tests and commits. Validate paths against the selected roots, including symlinks and newly created files. Show the requested changes and working directory. Treat general shell access and repository-supplied test commands as code execution. A worktree separates files but does not contain arbitrary processes.
- **MCP** accepts user-configured [stdio or Streamable HTTP](https://modelcontextprotocol.io/specification/latest/basic/transports) servers. Make launching a local executable a trust decision. Support explicit environment mappings, keychain references and [HTTP authorization](https://modelcontextprotocol.io/specification/latest/basic/authorization). Negotiate protocol versions and discover [tools](https://modelcontextprotocol.io/specification/latest/server/tools). Namespace by server, validate arguments, bind grants to the tool definition and treat results as untrusted content. Handle disconnects, cancellation, size limits and schema changes.
- **Installed agents** retain interactive PTYs for Claude Code, Codex, Gemini and configurable executables. Prefer structured adapters for delegated jobs. Validate installed versions against [Claude Code programmatic execution](https://code.claude.com/docs/en/headless) and [Codex non-interactive execution](https://developers.openai.com/codex/noninteractive/). Detect support for headless execution, trustworthy restrictions, structured output, cancellation and resumption separately. An interactive terminal alone cannot guarantee per-tool control.

Display which account or CLI login a run uses. A failed API request must never fall back to a logged-in CLI. Pass a minimal environment to processes. Do not inject UAW provider keys into terminals or unrelated servers. Check project hooks, local configuration and automatic tool discovery before allowing an external agent in a restricted run. When a process cannot meet the requested policy, explain the limitation and offer an appropriate alternative.

## Delegation and permissions

Treat the conversation tree as navigation and the run tree as execution. Persist both. A user can reopen a finished child, launch another run or fork it without reactivating the parent.

1. A user or model requests a child with a goal, context references, model or external agent, checkout choice, deadline and budget. Apply the same sharing rules as an ordinary send. An unattended job must already have authorization for its destinations.
2. Allocate from a shared parent budget. Bound parallel children, automatic recursion and total work. Reserve a worst-case amount before dispatch when enforcing a hard spending cap. If an agent cannot guarantee that bound, explain why the cap is unavailable and offer time or turn limits instead. Never silently downgrade a required cap. Child access is the intersection of parent permissions, project restrictions and the child request. Recheck at execution time. Tool output and model text cannot increase permissions.
3. Permit concurrent inspection. Hold one cooperative writer lease per checkout across GUI and worker processes. A parent yields its lease before waiting for a same-checkout writer or allocates an isolated worktree. Recheck the diff before acting on a stale snapshot. Account for edits made outside UAW.
4. Stream progress and return a concise result, cost, references and proposed changes. Cancellation cascades through active descendants, including subprocesses. Terminate and reap the process tree on each OS before releasing writer ownership. If a process cannot be confirmed stopped, surface recovery instead of assuming success.

Apply the [four permission modes](PRD.md#mcp-and-automations) at the engine boundary. Interactive work can ask before acting. Scheduled jobs default to read-only. Bind approvals to the concrete action and inputs. Persist pending approval requests and revalidate them on resume.

Unrestricted mode allows the user to opt a specific automation into unattended commands and external effects with the user's OS rights. Give it a conspicuous label and a disable action. Changing its target, tools, prompt or permissions requires a fresh decision. Still enforce cancellation, credential separation and configured budgets. Never let a child, imported schedule or repository setting opt itself in.

## Git and pull requests

Keep the local Git inspection safeguards. Discover worktrees and distinguish primary, user-managed and UAW-created checkouts. Detach missing paths without losing history. Check dirty state and running jobs before cleanup. Never automatically force-remove a working directory.

For GitHub, match the base repository and head owner, repository and branch through the [pull request API](https://docs.github.com/en/rest/pulls/pulls). Confirm ambiguous matches or accept a pasted PR URL. Persist the selected association through merges and branch deletion. Cache status by PR, refresh visible rows with backoff and revalidate on focus. Track head commit, checks, review state, draft state and merge separately. Distinguish offline, unauthorized and no match. Open validated browser URLs through the desktop opener.

## Scheduled execution

Register a per-user job using [macOS launchd](https://developer.apple.com/library/archive/documentation/MacOSX/Conceptual/BPSystemStartup/Chapters/ScheduledJobs.html), [Windows Task Scheduler](https://learn.microsoft.com/en-us/windows/win32/taskschd/task-scheduler-start-page) or a [Linux systemd user timer](https://www.freedesktop.org/software/systemd/man/latest/systemd.timer.html). The OS invokes the installed binary with `--run-due`. No renderer, login window, updater or interactive prompt should open. Pass identifiers only. A Linux machine without a compatible scheduler needs an explicit availability message.

- A worker calculates due instants from local recurrence rules and an IANA time zone. Store UTC instants. Treat a repeated wall-clock time as one occurrence by default. Coalesce missed runs after sleep into one catch-up unless the schedule says skip.
- Claim `(schedule_id, due_at_utc)` atomically and advance the next deadline. Record a heartbeat, deadline, policy revision and cancellation request. A duplicate wake-up finds the existing claim. Do not replay an action with an uncertain external outcome after a crash.
- Use a bounded run lifetime. Record unavailable keys, disabled accounts, missing agents, network failures or offline models. Keep a visible history, allow manual retry and produce a durable conversation plus optional notification. Respect quiet hours and avoid exposing private content in notifications.
- Reconcile scheduler registration after moving or updating the binary. Disable pending work when a schedule is paused, support canceling active runs and remove registration when the last schedule is disabled or the app is uninstalled. Test a real GUI quit and a signed-in user session. Running while powered off is outside scope.

## Preview isolation

Keep the main renderer's content security policy restrictive. Render generated HTML, React, SVG and Mermaid in a separately isolated preview with no Tauri command access, secrets, filesystem, MCP or network by default. Bundle supported libraries locally, handle unsupported imports explicitly and bound execution time. Restrict any communication to validated revision and display messages.

Validate the boundary early on every desktop target. [Tauri's capability documentation](https://v2.tauri.app/security/capabilities/) notes limits on distinguishing iframe requests on Linux and describes default command access. Explicitly constrain registered commands. Use a separate unprivileged renderer or process if a webview cannot meet the boundary. Offer source view on preview failure.

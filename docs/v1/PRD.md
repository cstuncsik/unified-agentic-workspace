# UAW 1.0 product requirements

**Unified Agentic Workspace** · Planning baseline · 22 December 2026

[Technical architecture](TECHNICAL_ARCHITECTURE.md) · [Implementation roadmap](IMPLEMENTATION_ROADMAP.md)

UAW is a free, MIT-licensed desktop assistant for macOS, Windows and Linux. A user brings their own provider keys or connects to a model server. They can start with a question, develop it into a project, delegate work across models and schedule follow-ups on their own computer.

This document defines the target release. The current 0.1 app implements a subset of the underlying infrastructure. The examples below describe proposed behavior.

## What should feel effortless

**Start a conversation.** Pick Anthropic, OpenAI or a local server. Ask a question without creating an account with UAW, a workspace, a project or a repository. Close the app, reopen that conversation and continue with a different model.

**Take a detour.** In a discussion of a product launch, ask a second model to check the pricing assumptions. Open its sub-session in the sidebar, start a further investigation there, then bring one conclusion back into the launch discussion. The original thread stays readable.

**Work on a pull request.** Attach a repository, choose or create a worktree, and ask an agent to make a change. Inspect the diff, run tests and commit with the configured permissions. Return later, hover over the PR icon beside the conversation and open the PR in the browser.

**Return to completed work.** Schedule a weekday briefing from selected sources. Quit the desktop app. On a morning when the computer is available, the briefing runs locally and leaves a conversation that the user can continue.

## Experience and navigation

Use Claude Desktop as the reference for layout, typography, interaction patterns and visual density. Retain UAW branding and customize the existing `@relements/core` design system. Support light and dark themes, keyboard navigation, visible focus, resizable panes and readable narrow windows.

- **Sidebar** — New chat, search, Projects, Artifacts, Automations, starred chats and recent conversations. Expand a parent in place. Keep its descendants together even when recency changes. Remember expansion and selection after restart.
- **Conversation** — A centered transcript with a compact composer, drag-and-drop attachments, model selection, reasoning controls, available tools and an accessible stop button. Show which model or agent produced each answer.
- **Right panel** — Open an artifact, file preview, diff or run detail beside the discussion. Closing the panel keeps the conversation and its work intact.
- **Settings** — Providers, local endpoints, external agents, MCP servers, permissions, memory, voice, shortcuts, appearance and updates. Show a connection test and actionable errors.

## Chat and knowledge

### Providers and history

- Support multiple named Anthropic and OpenAI accounts, along with Ollama, LM Studio and configurable OpenAI-compatible servers. Let users specify a base URL, optional key when supported and a model ID when discovery is unavailable. Additional API formats can have dedicated adapters.
- Stream responses. Support stop, retry, edit, regenerate, copy, Markdown, highlighted code, automatic titles, rename, search, star, archive and delete. Keep alternative replies accessible after editing or retrying.
- Switch provider or model inside a conversation. Before the first send to a different destination, show what history, files, project context, memory and tool results would be shared. Offer to exclude content, start a new conversation or cancel. Keep previous turns attributed to their original model.
- Reflect the selected model's capabilities. Explain unsupported inputs and offer alternatives. Never silently discard an attachment, change provider or imply that a local endpoint guarantees offline processing.
- Provide reasoning controls where supported, web search with source links, token counts and estimated cost per turn and conversation. Distinguish reported, estimated and unavailable values. Keep search and voice destinations visible, including when a local model is selected.
- Include reusable prompts, custom instructions, voice input with a reviewable transcript, a configurable global shortcut and a quick chat window. Quick chats can open in the main app without losing context.

### Projects, files and memory

- Projects group chats, reusable instructions, knowledge files, artifacts and optional repositories. A standalone chat can move into a project. A project can exist without a checkout.
- Attach images, PDFs, plain text, Markdown and source files by picker, paste or drop. Show processing state, size and any unsupported content. Distinguish a shared project file from a one-chat attachment.
- First include selected sources directly, with a visible context limit. Add incremental local indexing and retrieval for larger collections. Identify the file and location behind retrieved passages. Replacing or removing a file invalidates old passages.
- Make cross-conversation memory opt-in, inspectable, editable and deletable. Separate personal and project memories. Offer a temporary chat that neither reads nor writes memory. Exclude background access to unrelated chat history by default.

### Artifacts

Create an artifact from a response or a blank document. Edit and preview Markdown, code, HTML, React, SVG and Mermaid in the side panel. Switch between source and preview, restore a revision, copy and export. Link each generated revision to its originating turn. Preserve user edits when the model proposes a newer revision. Interactive previews work in isolation from conversations, files, credentials and tools.

## Sub-sessions and parallel work

| Action | What the child receives | What the parent receives |
| --- | --- | --- |
| Fork at a message | A snapshot of history through that message | A link to the alternative conversation |
| Create a sub-session | A user-selected goal, context and optional shared checkout | A navigable child with independent history |
| Delegate to an agent | A bounded task, selected context, model or installed agent, and allowed tools | Run progress, a result summary and links to evidence or changes |

Users and AI agents can create nested children. Support multiple levels without imposing a fixed depth on user organization. Show a breadcrumb when indentation becomes cramped. Each child can choose its own provider subject to sharing permissions. Opening, collapsing or archiving a branch does not cancel work. Stopping a delegated run stops its active descendants and preserves partial results.

Agents can delegate independent tasks in parallel. Apply a shared limit on concurrency, time, cost and automated recursion. A child cannot grant itself more access. Show waiting, running, needs approval, failed, stopped and completed states even when the parent is collapsed.

## Repositories and coding

- Retain repository attachment, validation, branch selection, worktree creation, status and diffs. Discover existing worktrees and distinguish them from those UAW creates. Let chats share a checkout or use an isolated one. Serialize conflicting writes.
- Offer native tools to read and edit files, run commands and tests, inspect changes and commit. Also integrate installed Claude Code, Codex and other configured agents, including the existing Gemini terminal path. Make the active identity and execution method clear before launching.
- Use GitHub first. Discover the PR for the linked repository and branch, with manual linking for forks or ambiguous matches. Show draft, open, merged and closed with distinct icons and accessible labels. Hover or focus reveals the PR number, title, state, review and check status when available. Clicking opens the PR in the default browser. Keep cached information visibly dated while offline.
- Keep local changes, remote checks and PR state separate. Closing or deleting a chat never removes a checkout or branch. Removing a managed worktree is a separate action that checks for running tasks and unsaved work.

## MCP and automations

Users can configure their own local stdio and remote Streamable HTTP MCP servers. Accept command and argument lists or endpoints, with credentials and authentication as supported. Allow connection testing, tool discovery, per-project enablement, per-tool permissions and clear handling of unavailable servers. Show proposed calls, arguments and results with secrets removed.

Automations run a user-defined prompt once or on a recurring schedule. Each has a time zone, target provider or agent, context, permitted tools, optional checkout, limits and notification preferences. Users can run now, pause, resume, edit, inspect prior runs and continue from a result. A run can create a conversation or append to a designated one.

| Permission mode | Behavior |
| --- | --- |
| Read-only | Allow approved inspection tools. Block changes, arbitrary commands and agents whose actions cannot be restricted. |
| Ask | Show the exact action before execution. A background run can pause and request a decision when the user returns. |
| Preapproved | Run only actions matching the saved tool, resource and argument rules. Pause on exceptions. |
| Unrestricted | The user explicitly enables unattended execution for this automation. UAW skips per-action prompts for its enabled integrations. Explain the potential for file changes, external actions and charges before enabling it. |

Default new automations to read-only. Display unrestricted status prominently and provide an immediate stop control. Show the last and next scheduled times, output, errors, usage and any missed runs. By default, catch up once when the computer becomes available again. A locked credential store or unavailable local model must produce a visible outcome.

## Scope and distribution

Repurpose this repository. Begin with a fresh database and leave earlier UAW data intact. Publish downloadable desktop builds, updates, the MIT license and third-party notices. Ordinary chat requires no Git installation, Node runtime or coding agent. Individual integrations can declare prerequisites.

Retire the task inbox, Kanban board, automatic coding checks, automatic review creation and mandatory dispatch workflow. Preserve useful Git and agent capabilities. The user decides when to run tests or automate a task.

Bundled local model hosting, a UAW cloud account, team sync and a hosted scheduler are outside the initial release. The [roadmap](IMPLEMENTATION_ROADMAP.md) defines how each stage will be verified.

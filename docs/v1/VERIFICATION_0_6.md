# UAW 0.6 verification

Recorded 23 December 2026. The starting point was `ecf4320` on `origin/main`, the merge of [PR #45](https://github.com/cstuncsik/unified-agentic-workspace/pull/45). The [0.5 report and screenshots](VERIFICATION_0_5.md) provided the visual and behavior baseline. The tests used disposable app and webview profiles, dummy credentials, scripted model streams, loopback search and MCP servers and a local fixture process. No paid API calls, personal servers or real user credentials were used.

## Checks

| Local check | 0.5 baseline | 0.6 development build |
| --- | --- | --- |
| `pnpm typecheck` and `pnpm e2e:typecheck` | Passed | Passed |
| `pnpm test` | 54 passed | 77 passed |
| `pnpm build` | Passed | Passed |
| `cargo test --locked --manifest-path src-tauri/Cargo.toml` | 249 unit + 1 binary passed | 285 unit + 1 binary passed |
| Linux desktop in WebKitGTK | 26 passed in 7 specs | 29 passed in 8 specs |

Rust tests used `GIT_CONFIG_GLOBAL=/dev/null` on macOS to keep local commit signing out of temporary Git fixtures. The two ignored OS credential probes have their own [Windows workflow](../../.github/workflows/keystore.yml). Strict Clippy passed with `cargo clippy --locked --manifest-path src-tauri/Cargo.toml --lib --tests -- -D warnings`. Changed-file Prettier and rustfmt checks and `git diff --check` passed.

The baseline used the cached 0.5 desktop image. The first full 0.6 run exposed a five-second WebDriver wait for saving a large local executable. The fixture now waits for verification to finish, and debug builds optimize hashing to keep the pre-launch check practical. The earlier desktop checks also caught a race between sidebar expansion and activity refresh. The complete suite passed with `pnpm e2e:docker`. Two additional frontend regression tests cover late partial updates, final replies and errors after a terminal checkpoint. A finished channel can no longer overwrite a newer run. After that change, the final frontend was rebuilt in a disposable copy of the same image and all eight specs passed again with screenshot capture and external networking disabled.

## Repeat the demo

Run `pnpm e2e:docker`. The [desktop spec](../../e2e/specs/tools.e2e.ts) controls the real Tauri app. Its [loopback fixture](../../e2e/tools.ts) records provider messages, calls, queries and closed streams. To repeat with captures after building the image, mount an empty output directory.

```sh
screens=$(mktemp -d)
docker run --rm --network none -e UAW_SCREENSHOTS=/screens \
  -v "$screens:/screens" uaw-e2e
```

1. Add the HTTP server, discover its timetable tool and select **Ask every time** for standalone chats. Enable MCP for the next message. Review the server, tool and arguments. Before approval there are zero tool invocations. Approve once and inspect the 07:15 departure at Pier 6. Switch destinations, review the portable pair and cancel. No new model request or invocation follows.
2. Enable web search and delegation for **Plan an island visit**. Approve **Check ferry departures** with delegation only and **Find the park hours** on the other account with search only. Both children wait for decisions at the same time. Collapse the parent to check the activity indicator and reopen each thread.
3. The ferry child asks for a search it was never granted. Only denial is available. Deny it, then approve **Check the night ferry**. Stop that grandchild while it streams. The fixture observes a closed connection. The partial answer remains visible. Search has received zero queries.
4. The sibling is still waiting. At 440 pixels review **Island park hours** and the exact search destination. Approve and check the single received query, the source link and the 09:00–18:00 opening hours. The parent is still waiting. Approve the return from the other account. Check the two results on the parent request, the citation, eight model requests and three children. Reopen the profile. The counters stay unchanged.
5. Configure the [local stdio peer](../../scripts/feasibility/mcp-fixture.mjs) with an absolute executable and the fixture path as a separate argument. Save stays disabled until the trust checkbox is selected. Test and discover the legacy `ping` definition.

## Screenshots

| Setup and tool use | Parallel research |
| --- | --- |
| [HTTP connection](screenshots/0.6/mcp-configuration.png) | [Shared limits](screenshots/0.6/shared-limits.png) |
| [Discovered tools and permissions](screenshots/0.6/mcp-discovery.png) | [Child request review](screenshots/0.6/child-review.png) |
| [Local command trust](screenshots/0.6/stdio-trust.png) | [Concurrent children](screenshots/0.6/parallel-children.png) |
| [Approval in dark mode](screenshots/0.6/permission-review.png) | [Collapsed activity](screenshots/0.6/collapsed-delegation.png) |
| [Saved call and result](screenshots/0.6/tool-history.png) | [Outside the child's allowance](screenshots/0.6/outside-allowance.png) |
| [Portable history review](screenshots/0.6/tool-transfer.png) | [Scoped stop and partial answer](screenshots/0.6/scoped-stop.png) |
| [Search review at 440 pixels](screenshots/0.6/search-narrow.png) | [Return across accounts](screenshots/0.6/handoff.png) |
| [Search citations in light mode](screenshots/0.6/web-citations.png) | [Parent result and budget](screenshots/0.6/delegation-result.png) |

## Authorization and storage

- [Migration 7](../../src-tauri/src/db/chat/0007_tools.sql) adds connections, scoped permissions, action history, policy revisions, run budgets and fork snapshots. The [upgrade test](../../src-tauri/src/db/mod.rs) opens a populated 0.5 profile and checks projects, nested chats, forks, variants, drafts, exclusions, attachments, citations, memory, usage and account references. Existing chats gain no grants.
- The [context plan](../../src-tauri/src/chat/context.rs) includes the requested definitions, destinations, limits and policy revision. Rust reconstructs it on send. The model sees only enabled tools. A proposed tool name, server description or result cannot grant access. Completed, portable call/result pairs can be reviewed and excluded in subsequent history. Forks keep their own copies. Temporary chats skip memory reads and writes. File retrieval and history search stay local.
- [Decisions](../../src-tauri/src/chat/tools/actions.rs) carry a single-use ID bound to an immutable proposal. Rust rejects unsupported arguments, duplicate JSON keys and stale policy. Before dispatch it checks the exact proposal, current project and ancestors, account revisions, deadline, cancellation and live definition. Editing connections or grants advances a profile-wide revision. This conservative choice can invalidate other pending tool runs. An integration edit or changed discovery also removes that server's grants across scopes.
- A project and standalone chats have separate MCP grants. **Off** omits the tool. **Ask every time** requires a decision on that proposal. **Preapproved** matches the full JSON argument object, including any resource. Exceptions need approval. **Read-only** requires an explicit grant and an inspection hint without a destructive hint. The server can misrepresent what it does. There is no general unrestricted mode.
- [Permission tests](../../src-tauri/src/chat/tests/permissions.rs) count real requests, inspect saved results and exercise denial, stop before dispatch, duplicate decisions, exact argument rules, changed schemas, revocation, project isolation, temporary chats, credential echoes and canceled connection tests. Reopening expires pending approvals and marks interrupted execution uncertain. There is no automatic retry or replay.
- [Delegation tests](../../src-tauri/src/chat/tests/delegation.rs) compare selected text with child requests, withhold an inbound transfer, remove a destination between approval and launch, move a child out of and back into scope during handoff and stop one subtree while a sibling streams. Run ancestry is independent of conversation navigation. The action claim, child creation and child count commit together.

## Shared limits

The defaults for a configured run are 300 seconds, 12 model requests, three concurrent operations, six children and two levels of automatic delegation. Independent manual chats have their own runs. A child draws from every ancestor's remaining requests and takes the earliest deadline. Waiting for approval or child results releases the shared operation slot. Each child starts with its reviewed goal, selected text and a subset of its parent's granted definitions. Findings are limited to 4,000 characters and ten citations, with usage and estimated cost where known. Crossing accounts, providers or endpoints requires review in both directions.

The optional hard limit covers model token charges at the documented Standard rate for [GPT-4o mini](https://developers.openai.com/api/docs/models/gpt-4o-mini) on `https://api.openai.com/v1`. The adapter explicitly requests default service and at most 16,384 output tokens. The [reservation](../../src-tauri/src/providers/models.rs) counts the entire 128,000-token context as input plus that full output allowance, using [Standard prices](https://developers.openai.com/api/docs/pricing/) of $0.15 and $0.60 per million tokens. Rounded upward, that reserves **$0.029031 per request** before dispatch. Failed or interrupted requests keep the reservation. This assumes the published rates and excludes taxes, later rate changes and account-specific billing adjustments.

The [ledger test](../../src-tauri/src/chat/tools/limits.rs) races eight attempts from two descendants under $0.06. Only two reserve funds. Other models, proxies, search and MCP have no supported worst-case price. A required cap blocks those combinations, including a child switching to an unsupported destination. The user can explicitly choose time and request limits alone. Saved, nonempty drafts keep numeric limits across restart with external tools off. Turning tools off keeps the limits. Removing the limits from the composer requires a separate confirmation.

## Supported integrations

| Integration | Verified behavior and limits |
| --- | --- |
| Model adapters | [Anthropic Messages](https://platform.claude.com/docs/en/build-with-claude/streaming), [OpenAI Responses](https://developers.openai.com/api/docs/guides/function-calling/) and compatible Chat Completions for [Ollama](https://docs.ollama.com/api/openai-compatibility), [LM Studio](https://lmstudio.ai/docs/developer/openai-compat/tools) and custom servers. [Wire tests](../../src-tauri/src/providers/tests/tools.rs) cover fragmented and interleaved calls, terminal events, malformed streams and native result roles. Continuations use local IDs. Opaque reasoning state stays out of history. A tool round requiring that state fails closed. Tool support depends on the selected model. |
| Web search | Explicit [SearXNG JSON search](https://docs.searxng.org/dev/search_api.html) or [Brave Search](https://api-dashboard.search.brave.com/documentation/services/web-search) with subscription key. Each query requires review, including on local models. GET requests can appear in the search service's logs. UAW keeps up to five sources, validates HTTP(S) links and opens them only on user action. |
| MCP protocol | Short-lived [stdio](https://modelcontextprotocol.io/specification/2026-07-28/basic/transports/stdio) or [Streamable HTTP](https://modelcontextprotocol.io/specification/2026-07-28/basic/transports/streamable-http) sessions. Supports 2026-07-28 discovery and [legacy initialization](https://modelcontextprotocol.io/specification/2025-11-25/basic/lifecycle) for 2025-11-25, 2025-06-18 and 2025-03-26. JSON and POST response streams, paged discovery and one call per verified session. Only discovery can negotiate down. No server-initiated requests, elicitation, media, session resumption or standalone event subscriptions. |
| HTTP and secrets | HTTPS or loopback HTTP, no endpoint credentials, query, fragment, redirects, automatic retries or system proxy. [MCP authorization](https://modelcontextprotocol.io/specification/2026-07-28/basic/authorization) supports an externally obtained bearer token or an unauthenticated endpoint. No interactive OAuth acquisition or refresh. Credentials use the OS keystore. A change of server requires clearing or replacing the credential. |
| Local execution | Explicit trust, absolute executable, literal arguments and a minimal environment with explicit mappings and one optional keychain-backed variable. A saved digest covers configuration, canonical executable and regular-file arguments up to 512 MiB combined. UAW rechecks before launch. [Unix tests](../../src-tauri/src/mcp/stdio_tests.rs) check replacement, environment isolation, cancellation and actual leader and descendant exit. Windows uses a suspended launch and a kill-on-close Job Object. |
| Resource limits | At most 64 enabled definitions, 16 calls per model response and 16 KiB per proposed argument object. Inline schemas up to 32 KiB with no external or recursive references. MCP discovery has a 512 KiB aggregate limit, 16 pages and 256 tools per server. Text and structured JSON results are limited to 32 KiB. The launch check has a 10-second timeout and the MCP session has 30 seconds, subject to earlier run cancellation. |

## Remaining limits

- Linux WebKitGTK provided desktop coverage. Native Windows and macOS layouts, Windows Job Object cleanup and live provider or third-party MCP interoperability still need platform testing. Desktop tests checked citation destinations without opening external sites.
- A trusted stdio program runs with the user's OS privileges. File checks cannot verify every interpreter dependency, prevent a file replacement race at launch or contain deliberately detached Unix processes. A stop cannot reverse an external effect. Unconfirmed cleanup or dispatch requires checking the server before retrying.
- The local database is readable without application-level encryption. Credentials and recognizable secret fields are filtered at integration boundaries. Arbitrary free text can still contain private data. Review tool arguments, selected context and findings before sharing. UAW treats tool content as untrusted data and keeps raw payloads, prompts and credentials out of diagnostics.

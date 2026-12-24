# UAW 0.8 verification

Development started on 24 December 2026 from `origin/main` at `f653b52`, the merge of [PR #47](https://github.com/cstuncsik/unified-agentic-workspace/pull/47). The [0.7 verification](VERIFICATION_0_7.md), [0.2 preview findings](FEASIBILITY_0_2.md) and [0.8 demo](IMPLEMENTATION_ROADMAP.md#08--interactive-artifacts) define the comparison.

## Results

| Check | Main at f653b52 | 0.8 development build |
| --- | --- | --- |
| Frontend and desktop type checks, production build | Passed | Passed |
| Vue and frontend tests | 93 passed | 121 passed |
| Rust | 323 unit, 1 headless | 344 unit, 1 headless. Two Windows keychain probes ignored locally. |
| Linux WebKitGTK | 37 cases across 11 specs | 43 cases across 12 specs, including six new artifact cases. |

Strict Clippy, Prettier and rustfmt on changed files and `git diff --check` passed. Vite warns about the lazy preview chunk of roughly 3.1 MB before compression. It contains the guest libraries and WebAssembly. Ordinary chat loads without that chunk. The initially cached Docker image contained only eight specs. A clean archive of the main tip rebuilt the full baseline. Docker had about 2 GiB free after that build. Local incremental runs reused the image, embedded the new production assets in a fresh Linux debug executable, then ran the current WebDriver specs and configuration with networking disabled. Mounting the host scripts over the image interfered with the restricted agent fixture. The original in-image fixture passed all four coding cases. The first full pass also caught a missing reference to attachments in the updated chat deletion warning. The warning now identifies both retained attachments and artifact versions.

## Run the demo

Run `pnpm install --frozen-lockfile`, then `pnpm e2e:docker`. To repeat just [the artifact spec](../../e2e/specs/artifacts.e2e.ts) inside the built image with screenshots, use an empty directory. The application sees two scripted loopback accounts. The [dashboard](../../e2e/dashboard.ts) and every prompt and response are synthetic.

```sh
screens=$(mktemp -d)
docker run --rm --network none -e UAW_SCREENSHOTS=/screens \
  -v "$screens:/screens" uaw-e2e bash -ec '
  Xvfb :99 -screen 0 1280x1024x24 >/tmp/xvfb.log 2>&1 &
  export DISPLAY=:99
  node_modules/.bin/wdio run wdio.conf.ts --spec e2e/specs/artifacts.e2e.ts'
```

1. Ask qwen3 on **Home** to generate an interactive dashboard. Create **Harbor departures** from the reply. Check that v1 matches the bytes inside its JSX fence, including the final newline. Select **Preview** and choose **Next week**. The total changes from 423 to 497.
2. Edit the title inside the source and save v2. Edit again without saving a version. Attach v2 using **Revise in chat**, choose mistral on **Studio** and request a green Friday bar. Cancel the first review. The request counter stays at one.
3. Review again and send. Check the second request for exactly one copy of v2 and no v1, unsaved edit or private reasoning. Compare the v3 proposal to the retained draft. Inspect history, restore v1 as v4 and export. The test compares the resulting bytes to the original source. Only this spec enables an isolated debug export destination in the disposable profile.
4. Restart the application. Verify the two generated message links, saved versions, original model labels, exact draft and absence of replay. Create blank artifacts for the other formats. Check a private HTML click handler, blocked resources, malformed JSX, a missing dependency and an exception.
5. Click the loop fixture, interrupt it with **Stop**, then restart and repeat without intervention. The second run must time out. Open the source again and check the draft after closing and reopening the panel.

| Create and interact | Share and edit | Recover and inspect |
| --- | --- | --- |
| [From a response](screenshots/0.8/creation-dark.png) | [Review v2](screenshots/0.8/review.png) | [Recovered draft](screenshots/0.8/recovered.png) |
| [Source](screenshots/0.8/source-dark.png) | [Concurrent edits](screenshots/0.8/conflict.png) | [Syntax error](screenshots/0.8/error-syntax.png) |
| [React in dark mode](screenshots/0.8/dashboard-dark.png) | [Compare](screenshots/0.8/compare.png) | [Import error](screenshots/0.8/error-import.png) |
| [React in light mode](screenshots/0.8/dashboard-light.png) | [History](screenshots/0.8/history.png) | [Runtime error](screenshots/0.8/error-runtime.png) |
| [452 px window](screenshots/0.8/dashboard-narrow.png) | [Restore](screenshots/0.8/restore.png) | [Stopped](screenshots/0.8/stopped.png) |
| [HTML control](screenshots/0.8/isolated-html.png) | [Message link](screenshots/0.8/message-links.png) | [Timed out](screenshots/0.8/timeout.png) |
| [Mermaid flowchart](screenshots/0.8/mermaid.png) | | |

## Platform checks

| Target | Evidence | Coverage |
| --- | --- | --- |
| Linux arm64, Debian 12 WebKitGTK | Real Tauri debug app, Xvfb + WebKitWebDriver | Full demo, six formats, display and network controls, loops and restart. All screenshots above. |
| macOS 27.2.1 arm64 WKWebView | Real Tauri app with a staged test script and disposable profile | Six formats, React and HTML clicks, host denial, loopback sentinel, manual Stop, timeout and draft checks. |
| Windows WebView2 | [Windows runner](../../.github/workflows/artifact-preview.yml) | Real Tauri app on a hosted Windows runner. Same positive and negative controls as macOS. No local Windows desktop. |

Two early macOS runs timed out on a small Markdown document. Markdown, code and SVG now use a smaller [static parser worker](../../src/preview/markup.worker.ts) and skip JavaScript VM initialization. Three consecutive full macOS probes passed with this split. The [first Windows run](https://github.com/cstuncsik/unified-agentic-workspace/actions/runs/51543909772) passed the in-app assertions and then failed to remove a busy WebView2 profile. Teardown now stops the disposable app’s process tree on Windows and rescans the temporary directory on transient errors. [PR checks](https://github.com/cstuncsik/unified-agentic-workspace/pull/48/checks) track the complete rerun. A [separate Windows job](https://github.com/cstuncsik/unified-agentic-workspace/actions/runs/51543909830) passed both keychain probes, process cleanup and native file publication.

On macOS or Windows with a desktop session and Node 22.13 or newer, run `node scripts/feasibility/artifacts.mjs`. The [probe](../../scripts/feasibility/artifacts.mjs) builds the real frontend and Rust binary with a separate Cargo profile. A [test-only module](../../scripts/feasibility/artifacts-ui.js) exercises the production UI. No privileged test command is added. It checks for positive output and state changes before accepting denials. It also checks for six durable drafts, zero new accounts, actions, runs or prompts, and no connections to a loopback sentinel. A silent renderer fails the probe. Unsupported targets retain the editor. The [worker lifecycle tests](../../tests/previewLifecycle.test.ts) simulate transport errors, silence, late, duplicate and stale events. They do not simulate an OS crash. The earlier standalone iframe probes are not evidence for this implementation.

## Isolation and limits

[Tauri capabilities](https://v2.tauri.app/security/capabilities/) describe default app command access and Linux iframe limitations. The [app permission](../../src-tauri/permissions/main.toml) explicitly grants the registered commands to the local main webview. The [CSP](../../src-tauri/tauri.conf.json) disables frames, objects and form submission. It permits the bundled worker and [WebAssembly compilation](https://v2.tauri.app/security/csp/) without enabling JavaScript eval in the app. The implementation avoids putting generated scripts in a browser document with [WebKit message handlers](https://developer.apple.com/documentation/webkit/wkusercontentcontroller), [WebKitGTK bindings](https://webkitgtk.org/reference/webkit2gtk/stable/class.UserContentManager.html) or [WebView2 host objects](https://learn.microsoft.com/en-us/microsoft-edge/webview2/concepts/security).

- Only the selected buffer, format, revision ID and sequence number cross into a fresh [worker](../../src/preview/renderer.worker.ts). The [static parser](../../src/preview/markup.ts) produces an inert tree for Markdown, code and SVG. HTML, React and Mermaid load the scripted renderer on demand. Only HTML and React accept further input, a local click target number. The guest is a [QuickJS interpreter](../../src/preview/sandbox.ts) compiled to WebAssembly without an OS module, native callbacks, module loader or app globals. It receives a private LinkeDOM document. Sucrase transforms JSX locally. React 18 and ReactDOM are bundled at build time. Mermaid layout runs inside the interpreter too. Earlier direct layout in a worker failed on WebKit because ELK tried to act as the worker. No generated dependency installation or remote fallback exists.
- A separate [display validator](../../src/preview/display.ts) reconstructs text and a limited set of HTML and SVG elements. It discards executable attributes, links, frames, stylesheets, URL-bearing resources and arbitrary CSS. Shadow DOM scopes styling only. No guest HTML, CSS rules, JavaScript functions, native IPC or guest exception strings are passed through to the application. Output must belong to the active worker, revision and expected request. The [tests](../../tests/preview.test.ts) include forged trees and malformed inputs.
- Preview input is limited to 131,072 UTF-16 code units, diagram input to 8,192 and returned JSON to 262,144. The display pass accepts at most 3,000 visited nodes and 48 levels. [QuickJS limits](https://bellard.org/quickjs/quickjs.html) set a 24 MiB runtime allocation budget, a 512 KiB stack limit and a 2.5 second interrupt per evaluation. The host allows five seconds per load or click. Stop, timeout, supersession and close use [worker termination](https://developer.mozilla.org/en-US/docs/Web/API/Worker/terminate). This design does not put an OS memory quota on the webview, compiler or native layout engine.
- HTML scripts and React components support synchronous local clicks. No timer loop, browser navigation, remote images, external scripts, file picker, real clipboard, full form controls or arbitrary npm imports are available inside a preview. CSS and SVG use a subset of properties and shapes. Mermaid supports the bundled renderer’s flow, sequence, class, state and entity-relationship diagrams. Review source before running exported files outside UAW.

## Storage, sharing and recovery

- [Schema 11](../../src-tauri/src/db/chat/0011_artifacts.sql) adds conversation-scoped artifacts and immutable revisions. The [populated upgrade test](../../src-tauri/src/db/mod.rs) opens schema 10 twice and checks chat state, managed checkouts, GitHub links, tool policy, budgets and recovery. The old workspace database is untouched.
- The [Rust store](../../src-tauri/src/chat/artifacts/mod.rs) checks ownership and the base and draft generation under a write transaction. A stale save becomes a separate immutable version. A stale restore requires a fresh choice. The [editor](../../src/stores/artifactEditor.ts) shares the [ordered draft writer](../../src/stores/draftWriter.ts) with chat. Only acknowledged writes survive a process crash. Keep a failed draft open or save it separately before quitting. Source is limited to 256 KiB of UTF-8 per version. History currently loads all versions of one artifact. Very large comparisons fall back to both texts.
- [Message references](../../src-tauri/src/chat/artifacts/messages.rs) store exact run IDs and original destinations. Forks copy only referenced revisions from the visible prefix into the new chat. Deleting the parent retains these copies. If a version came from a different branch, the editor retains attribution and omits the unavailable message link. Children never inherit the parent editor draft. Moving, archiving or detaching chats leaves artifact ownership with their chat. SQLite remains locally unencrypted.
- [Context](../../src-tauri/src/chat/context.rs) includes an explicit, single-send saved revision under the existing 128 KiB text budget. Review binds the source, version, selected head, destination and scope. Rust rechecks the selection when recording and before dispatch. A clean base can advance on completion. Changed bases or drafts keep the proposal separate. Stopped and interrupted attempts preserve partial replies without proposing a version. Converted replies and revision results are withheld from later automatic history. Other text may still quote a source. Delegation requires selected context and review. A child gets no authority to edit the parent. [Regression tests](../../src-tauri/src/chat/tests/delegation.rs) verify that delegated prompts containing source remain excluded from automatic history through retries, edits, fresh sends and forks. Replies converted to artifacts also withhold their related tool history.
- [Export](../../src-tauri/src/commands/artifact_docs.rs) resolves a saved revision, releases the database lock and opens a native save picker. The frontend supplies no path. [Publication](../../src-tauri/src/chat/tools/native/files.rs) reuses pinned file checks, requires confirmation for replacement and verifies bytes after publication. Choose a simple ASCII filename outside the profile and a regular, single-link UTF-8 destination under the size limit. Native picker and confirmation clicks still need manual testing. The debug fixture and Rust tests cover file creation, replacement, cancellation, changed content and rejection of unsafe paths.

## Repeat the other checks

```sh
pnpm typecheck
pnpm e2e:typecheck
pnpm test
pnpm build
GIT_CONFIG_GLOBAL=/dev/null cargo test --locked --manifest-path src-tauri/Cargo.toml
cargo clippy --locked --manifest-path src-tauri/Cargo.toml --lib --tests -- -D warnings
git diff --check origin/main
```

The test-only Git override keeps developer signing preferences out of throwaway repositories. No paid API call, live external agent, external preview request or personal credential is needed for the demo.

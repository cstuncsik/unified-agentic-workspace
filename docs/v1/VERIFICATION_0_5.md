# UAW 0.5 verification

Recorded 23 December 2026. The starting point was `c4cc3f5`, the merge of [PR #44](https://github.com/cstuncsik/unified-agentic-workspace/pull/44). The [0.4 report](VERIFICATION_0_4.md) and its seven screenshots provided the reference for navigation, legibility and the review dialog. All provider tests used synthetic inputs and deterministic loopback servers. No paid calls or real provider credentials were used.

## Checks

| Local check | 0.4 baseline | 0.5 development build |
| --- | --- | --- |
| `pnpm typecheck` and `pnpm e2e:typecheck` | Passed | Passed |
| `pnpm test` | 41 passed | 54 passed |
| `pnpm build` | Passed | Passed |
| `cargo test --locked --manifest-path src-tauri/Cargo.toml` | 231 unit + 1 binary passed | 249 unit + 1 binary passed |
| Linux WebKitGTK desktop | 19 passed in 6 specs | 26 passed in 7 specs |

The Rust test process on macOS used `GIT_CONFIG_GLOBAL=/dev/null` to isolate temporary Git fixtures from local signing. The two OS credential probes are ignored locally and run separately in [Windows CI](../../.github/workflows/keystore.yml). Strict Clippy passed with `cargo clippy --locked --manifest-path src-tauri/Cargo.toml --lib --tests -- -D warnings`. Prettier and rustfmt passed on changed source files.

The baseline used the cached 0.4 desktop image. The 0.5 suite ran with `pnpm e2e:docker` and again with screenshot capture. The final source changes were rebuilt with `pnpm e2e:build` in that image and tested with external networking disabled. A first run exposed a WebKit text lookup that skipped a visible ellipsized filename. The test now checks the full title. Each worker also uses its own driver ports to prevent a failed spec from carrying a disposable profile into the next one.

## Repeat the roadmap demo

Run `pnpm e2e:docker`. The [projects spec](../../e2e/specs/projects.e2e.ts) compares the checked review items with actual requests, in order, including the inline image data. The WebDriver harness uses isolated application data, webview storage and a dummy key store. To save the same views, run the built image with a directory mounted for captures.

```sh
screens=$(mktemp -d)
docker run --rm --network none -e UAW_SCREENSHOTS=/screens \
  -v "$screens:/screens" uaw-e2e
```

1. Create **Danube field guide** with instructions. Drop a two-page PDF into the project, paste a Markdown file into the chat, opt into both memory scopes and edit the project memory. Insert a saved prompt. Check the inspector before the first request. Only page 2 has the ferry timetable. The server receives the 07:15 departure from Pier 6 and no visitor centre text. Review a proposed memory from the reply and cancel.
2. Change the account from Home to Studio. Check the endpoint, instructions, history, file text, page citation and memories. Cancel and verify the request count is unchanged. Uncheck the chat file and send. Check that the file and private reasoning are absent from the request.
3. Ask the same question in **Alpine trails**. The personal preference is available. The first project's files, instructions, memory and chat history are absent. A standalone temporary chat sends only its prompt. Move it into the first project, attach a separate text file and check the 440-pixel view. It can use both file scopes while both memory scopes stay off.
4. Replace the PDF with an 08:40 departure from Pier 4. Only the new passage appears as a source. Remove the file, restart, verify zero replay and ask again. Neither version is retrieved. The former answer still appears in assistant history. The fixture deliberately distinguishes history from retrieved evidence.
5. Send just the new prompt in a fresh chat. Move it to the project, then disable and delete memories and remove the project. The chat and its earlier messages remain available without shared context.
6. Import a malformed PDF and check the visible error. Attach a PNG, confirm that a text-only destination blocks sending, cancel without a request and explicitly select `llava`. Compare the reviewed and received image, including its 72 × 48 dimensions. Fork the reply, delete the source chat and send again. The fork retains the same image. Check that a 132,000-byte draft raises a local warning without another request.

## Screenshots

| Dark | Light |
| --- | --- |
| [Project instructions and shared PDF](screenshots/0.5/project-files.png) | [Destination review with one excluded file](screenshots/0.5/project-review.png) |
| [Context, file ownership and cited retrieval](screenshots/0.5/context-inspector.png) | [Replacement timetable and original history](screenshots/0.5/revised-timetable.png) |
| [Personal and project memory](screenshots/0.5/memory.png) | [Text-only image warning](screenshots/0.5/text-only-image.png) |
| [Proposed memory before saving](screenshots/0.5/proposed-memory.png) | [Vision model and image preview](screenshots/0.5/vision-image.png) |

[Temporary chat at 440 pixels](screenshots/0.5/temporary-narrow.png) · [Temporary chat with both file scopes at 440 pixels](screenshots/0.5/temporary-project-narrow.png)

## Design and privacy checks

- [Migration 5](../../src-tauri/src/db/chat/0005_library.sql) extends the isolated profile. The [upgrade test](../../src-tauri/src/db/mod.rs) opens a populated 0.4 database with nested chats, a fork, variants, a reviewed draft, a scratch draft, usage, events and an account. Comparing the parts available at each turn with its saved manifest recovers prior exclusions even when the user later selects a different variant.
- The legacy project model requires workspace membership and a coding mode. The [v1 library](../../src-tauri/src/chat/library.rs) instead reuses the profile, migration runner, conversation IDs, draft lifecycle and existing navigation. Moving affects one chat. New children and forks inherit membership and temporary status at creation. A child starts with independent history. Forks keep a frozen prefix and its sharing choices. Removing a project detaches its chats, including running ones.
- [Migration 6](../../src-tauri/src/db/chat/0006_files.sql) keeps immutable file bytes in SQLite so publishing an index, tracking sent copies and reclaiming storage use the same transaction. The reserved attachments directory needs no paths supplied by the webview. Only currently owned, ready sources are searchable. Sent chat files survive in referenced messages and forks. A fork activates only versions still live and shared through its fork point. Shared project files always require current membership.
- The [file tests](../../src-tauri/src/chat/files/tests.rs) check invalidation **before** extraction, a late worker losing to a newer replacement, failed writes, overload, corrupted and oversized input, restart, line locations, bounded retrieval and cleanup after the last reference. Only the changed file is reindexed. No embeddings or external extraction services are used.
- One [Rust plan](../../src-tauri/src/chat/context.rs) supplies inspection, review, the run manifest and the adapters. Execution rebuilds it and compares the exact destination, head, selected turn, revisions, content, capabilities and exclusions. Portable additions require review even on the same account. Files are untrusted user content. Only project instructions get the system role. Runs retain ordered history IDs and versioned source references without duplicating memory text. Skipping an unavailable or unmatched source only applies to that request.
- The [engine tests](../../src-tauri/src/chat/tests/library.rs) exercise stale approvals, retries, forks, movement, mid-run removal, memory isolation and exact byte limits. The [wire tests](../../src-tauri/src/providers/tests.rs) check inline images for [Anthropic Messages](https://platform.claude.com/docs/en/build-with-claude/vision), [OpenAI Responses](https://developers.openai.com/api/docs/guides/images-vision/) and [compatible chat completions](https://docs.ollama.com/api/openai-compatibility). Unknown model IDs default to text only. Image requests without reported input usage leave input tokens and cost unavailable.

## Remaining limits

- Real desktop coverage is Linux WebKitGTK. The tests synthesize file selection, paste and drop events inside the app. Physical clipboard and native picker interactions, native macOS and Windows layouts and live model compatibility remain unverified.
- Up to 128 imported copies per chat or project, 8 MiB each. UAW sees explicit replacements. It does not watch original paths. Direct inclusion covers UTF-8 text up to 16 KiB. Larger text and PDFs use SQLite FTS5 with up to 24 keywords and four matching passages of up to 3,072 bytes per source. This is lexical search. Ambiguous questions may need more specific terms.
- PDF extraction supports text-based, unencrypted documents up to 250 pages. There is no OCR. Parsing runs in process on blocking workers, with two concurrent imports, size limits and time checks between pages. An individual parser call has no hard timeout. Images are still PNG/JPEG, at most 8,000 pixels on either edge and 48 MiB decoded. Re-encoding removes metadata and can change JPEG quality.
- File previews are bounded at 512 KiB of text and 16 MiB of image data. The stricter request budget is 128 KiB of UTF-8 text plus 8 MiB of re-encoded images, excluding protocol framing. An endpoint can impose smaller limits. Memory is explicitly saved by the user. Temporary chats remain in local history. Local SQLite storage is readable, and deletion does not guarantee forensic erasure or recall previously sent data.

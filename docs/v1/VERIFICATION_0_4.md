# UAW 0.4 verification

Recorded 23 December 2026 against `53fa7a8`, the merge of PR #43. The [roadmap](IMPLEMENTATION_ROADMAP.md) demo ran in a real Tauri window under Linux WebKitGTK and Xvfb. Each spec used a disposable profile, an isolated key store and scripted loopback responses. No paid calls or real provider credentials were used.

## Results

| Local check | 0.3 baseline | 0.4 development build |
| --- | --- | --- |
| `pnpm typecheck` and `pnpm e2e:typecheck` | Passed | Passed |
| `pnpm test` | 31 passed | 41 passed |
| `pnpm build` | Passed | Passed |
| `cargo test --locked --manifest-path src-tauri/Cargo.toml` on macOS | 222 unit and 1 binary passed, 2 ignored | 231 unit and 1 binary passed, 2 ignored |
| Linux desktop | 14 passed across 5 specs | 19 passed across 6 specs |

Clippy passed with `--lib --tests -- -D warnings`. Prettier and rustfmt passed on changed source files. The Rust test process alone used `GIT_CONFIG_GLOBAL=/dev/null` for the local Git signing setup. The two ignored tests are the separate OS credential probes in the [Windows workflow](../../.github/workflows/keystore.yml).

Docker Hub timed out fetching metadata for `rust:1-bookworm` during `pnpm e2e:docker`. The cached 0.3 desktop image supplied the baseline. Its app shell, chat engine entry point and chat spec matched the merge by SHA-256. Using that image as a build layer, I copied the current checkout, ran `pnpm e2e:build` to rebuild the frontend and Rust binary, then ran the complete WebDriver suite. Both that build and the test container ran with external networking disabled. No dependencies changed.

## Reproduce the desktop demo

Run `pnpm e2e:docker` with Docker Hub available. The [history spec](../../e2e/specs/history.e2e.ts) checks the requests received by its local server.

1. Rename and star the Budapest chat. Regenerate its second reply, continue, then fork at that second reply. Switch from the Ollama account to LM Studio. Cancel review and verify the request count stays at four.
2. Edit the original. Reopen the fork and confirm the draft and LM Studio selection survived. Send after review. The request contains exactly two original user messages, their selected replies and the follow-up. It omits the later source turn, the other variant and the edit.
3. Create five nested independent children. Each first request contains only its own prompt. Keep drafts in two chats, collapse an ancestor and restart. Check the selected leaf, draft, saved expansion state and unchanged request count.
4. Search for “funicular” with Ctrl+K. Open the matching grandchild with Enter and verify the expanded path and focused turn. At 440 pixels, check that navigation, messages and the composer fit. Return the answer to its parent, verify the original draft is still present and cancel review. No request is sent.
5. Stream in both a child and the root. Collapse the root and stop its own reply. The child socket stays open and its activity stays visible. Archive the root, reopen the child and restart during the stream. Verify the partial reply is marked interrupted without replay.
6. Delete the archived source after confirmation. The children remain accessible. Continue the fork and compare the entire request with the original prefix plus the fork’s own conversation.

## Screenshots

| Dark theme | Light theme |
| --- | --- |
| [Five nested children and a saved draft](screenshots/0.4/nested-tree.png) | [A match inside a reply](screenshots/0.4/search.png) |
| [Fork boundary, breadcrumb and model change](screenshots/0.4/fork.png) | [Revealed path and focused reply](screenshots/0.4/revealed.png) |
| | [Collapsed activity after stopping the root](screenshots/0.4/collapsed-activity.png) |
| | [Parent draft and destination review](screenshots/0.4/return-review.png) |
| | [440-pixel window](screenshots/0.4/narrow-path.png) |

To capture the same views after building the Docker image, mount a disposable directory. The optional capture reads only the isolated Xvfb display.

```sh
screens=$(mktemp -d)
docker run --rm --network none -e UAW_SCREENSHOTS=/screens \
  -v "$screens:/screens" uaw-e2e
```

## Decisions and additional coverage

- [Migration 4](../../src-tauri/src/db/chat/0004_history.sql) only changes the isolated v1 database. The [upgrade test](../../src-tauri/src/db/mod.rs) starts with populated 0.3 tables. It checks the selected path, alternative, context exclusion, attribution, usage, account revision, model lists, key reference, events and foreign keys. The desktop restart test still checks a populated legacy profile and startup with an empty executable search path.
- Titles use the first prompt locally, capped at 80 characters. Renaming makes the title independent of future turns. Search returns one literal, case-insensitive match per conversation, including archived chats, older variants and saved fork text. Drafts, provider metadata and live checkpoints are outside search.
- [Engine tests](../../src-tauri/src/chat/tests/history.rs) cover cycle rejection, atomic path reveal and rollback, immutable forks at either role, nested forks, edits, retries, archived parents and deletion during concurrent work. The snapshot stores public attribution and visible text. Excluded content stays visible locally. The context builder respects both the original manifest and later exclusions when retrying. Only local runs contribute to a chat’s usage.
- Navigation parents, turn predecessors and future execution parents are separate. No automated delegation is enabled. A child result appends only the chosen reply to the parent draft. The review requirement persists through restart. Choosing a fresh chat sends only the reviewed prompt.
- [Store and shell tests](../../tests/chat.test.ts) exercise concurrent channels, stale model choices, coalesced draft writes, storage failures and recovery after a renderer reload. [Tree tests](../../tests/chatTree.test.ts) cover keyboard movement, delayed search results and iterative traversal through 12,000 levels.

## Remaining limits

- Desktop interaction coverage is Linux only. Native macOS and Windows GUI behavior, live model servers and real provider credentials were not exercised.
- Search scans saved text. Snapshot storage grows with the copied prefixes. Large on-disk histories have not been benchmarked.
- Composer drafts persist in readable local SQLite storage. In-progress edits of existing messages stay in memory across navigation. A restart restores the underlying draft. An abrupt shutdown can lose uncommitted keystrokes or streaming text since the last checkpoint. The [0.3 request limits and usage caveats](VERIFICATION_0_3.md) still apply.

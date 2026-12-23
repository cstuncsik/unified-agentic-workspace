# UAW 0.3 verification

Recorded 22 December 2026. The [0.2 baseline](VERIFICATION_0_2.md) was rerun on `db8242a`, the merge of PR #42. Tests used disposable profiles, dummy credentials and deterministic servers bound to loopback.

| Local check | 0.2 baseline | 0.3 development build |
| --- | --- | --- |
| `pnpm typecheck` and `pnpm e2e:typecheck` | Both passed | Both passed |
| `pnpm test` | 15 passed | 31 passed |
| Rust on macOS | 195 unit and 1 binary passed, 2 ignored | 222 unit and 1 binary passed, 2 ignored |
| Linux desktop with WebKitGTK and Xvfb | 9 passed across 4 specs | 14 passed across 5 specs |
| `pnpm build` | Built by Docker | Passed locally and in Docker |

The Rust tests ran with `GIT_CONFIG_GLOBAL=/dev/null` for temporary Git fixtures. Without that process-local override, the machine’s commit signing setup needs access to an agent socket unavailable in the sandbox. The two ignored tests are the separate OS keychain probes run by the [Windows workflow](../../.github/workflows/keystore.yml). Rust Clippy passed for the library and tests. Some untouched legacy Rust files differ from the current rustfmt defaults.

## Reproduce the demo

Run `pnpm e2e:docker` from the repository root. The build fetches dependencies. The test container runs with `--network none`, leaving loopback available. The [desktop spec](../../e2e/specs/chat.e2e.ts) drives the real Tauri app and checks the actual HTTP requests.

1. Add named Anthropic, OpenAI and Ollama accounts. Discover the first model with the connection test and enter the other IDs manually. Send with Enter and select a reasoning effort. Stop a stalled Anthropic response and check that the socket closes.
2. Restart, reopen the stopped reply, switch to the light theme and select OpenAI. Cancel review and check that the request count stays at one. Exclude the assistant text and confirm the exact two user messages sent to Responses.
3. Continue with Ollama at 440 pixels wide. Check that the excluded text, private reasoning and provider IDs stay out of the request. Copy highlighted code and inspect the original model labels, reported usage, estimates and unknown prices.
4. Send in a fresh chat with a rejected key. The server receives only the new prompt. The fixture checks for a marker left by any invocation of fake logged-in Claude, Codex or Gemini executables on the Linux search path. The error omits the provider response body. SQLite and its WAL contain no fixture secrets.
5. Restart again during a running response. Check the interrupted partial reply, retry, regenerate, edit and return to the original variant. Opening history produces no generation request.

[Engine tests](../../src-tauri/src/chat/tests.rs) also cover pending-before-send ordering, stale review and account revisions, context limits, unknown models, writer ownership and failed final writes. [Account tests](../../src-tauri/src/accounts/tests.rs) exercise a locked credential store, key rotation and rollback, endpoint confirmation, discovery caching and redaction. [HTTP adapter tests](../../src-tauri/src/providers/tests.rs) cover all five provider choices including LM Studio and custom compatible endpoints, malformed events, premature EOF, token limits, rejected keys, redirects and missing models.

## Screenshots

[Streaming](screenshots/0.3/streaming.png) · [Provider setup](screenshots/0.3/account-setup.png) · [Destination review](screenshots/0.3/destination-review.png) · [Local chat and usage](screenshots/0.3/local-chat.png) · [440-pixel window](screenshots/0.3/narrow.png)

To capture the screens again after building the image, use an empty output directory. The optional capture uses ImageMagick on the container’s isolated Xvfb display because WebKitGTK’s WebDriver screenshot command intermittently hung on the modal after restart.

```sh
mkdir -p /tmp/uaw-screens
docker run --rm --network none -e UAW_SCREENSHOTS=/screens \
  -v /tmp/uaw-screens:/screens uaw-e2e
```

## Limits and coverage gaps

- No live accounts, installed model servers, real user keys or paid calls were used. Linux supplied desktop interaction coverage. Native macOS and Windows GUI interactions and the real macOS and Linux credential services remain unverified.
- The [context builder](../../src-tauri/src/chat/context.rs) rejects more than 128 KiB of selected UTF-8 text, including the new prompt. A model may have a lower limit. The engine coalesces stream updates and checkpoints at 75 ms intervals. A crash can lose text since the last checkpoint. Stopping closes the request and cannot guarantee the server stops billing.
- Compatible servers must provide streaming Chat Completions with a terminal `[DONE]` event. UAW treats incomplete streams as failed replies with any visible text preserved. Discovery uses the models endpoint. Manual IDs work independently of discovery.
- The [dated model table](../../src-tauri/src/providers/models.rs) uses standard short-context USD rates from [Anthropic](https://platform.claude.com/docs/en/about-claude/pricing) and [OpenAI](https://developers.openai.com/api/docs/pricing). It matches exact provider and model IDs. Estimates omit discounts, cache effects and special tiers. Missing counts are approximated at four visible characters per token when there is text. Hidden reasoning can make actual usage higher. Missing prices or counts make the corresponding conversation total unavailable.
- Recents uses the first prompt on the selected path. Advanced history, conversation trees, attachments, tools, projects and automation remain outside [0.3](IMPLEMENTATION_ROADMAP.md).

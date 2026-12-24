# Contributing to UAW

Start with the [product requirements](docs/v1/PRD.md), [architecture](docs/v1/TECHNICAL_ARCHITECTURE.md) and [release gate](docs/v1/IMPLEMENTATION_ROADMAP.md#10--open-source-release). The [audit](docs/v1/AUDIT_1_0.md) distinguishes the legacy app from the current release candidate.

## Work in isolation

1. Install the [Tauri 2 prerequisites](https://v2.tauri.app/start/prerequisites/), stable Rust, Git, Node 22.18 or later and the exact pnpm in [package.json](package.json). On Debian-family systems include ALSA headers. WebDriver also needs WebKitGTK’s driver, Xvfb, xdotool and tauri-driver. See the [Linux job](.github/workflows/e2e.yml).
2. Branch from current main. Run `pnpm install --frozen-lockfile`. Keep the pnpm and Cargo locks under version control.
3. Set a fresh, absolute **debug** profile before launching. Use dummy credentials and loopback services. Isolated debug credentials are plaintext fixtures. The override does not isolate OS-wide effects from commands or shortcuts. Do not connect personal accounts or checkouts. For installed builds use a disposable VM or OS account. **Release builds ignore the override.**

On macOS or Linux, run in a new shell.

```sh
export UAW_TEST_DATA_DIR="$(mktemp -d)"
pnpm tauri dev
```

On Windows, run in a new PowerShell session.

```powershell
$env:UAW_TEST_DATA_DIR = Join-Path ([IO.Path]::GetTempPath()) ([Guid]::NewGuid().ToString())
pnpm tauri dev
```

After testing, quit UAW, verify worker and child-process cleanup, and discard only the temporary profile you created. Do not run installer tests against your own data.

## Make a change

- Keep the conversation usable without a project, repository, Git, Node or external agent. Reuse Vue, Pinia and the existing Relements theme. Check keyboard navigation and focus return, accessible names, narrow layouts, scaling, both themes and long text.
- Keep provider calls, context decisions, secrets, policy checks and scheduler claims in Rust. A webview or saved transcript cannot grant access. Never add app capabilities to artifact previews. Test cancellation and uncertain effects without live purchases or remote writes.
- Add a new v1 migration for schema changes. Preserve existing histories, app identifiers, credentials, worktrees and tags. Cover upgrade, rollback on failure, simultaneous startup and refusal of unknown schemas.
- Include a focused regression test. For new dependencies or assets record the source, version, provenance and redistribution terms. Regenerate [third-party notices](docs/v1/LICENSES_1_0.md). Only submit work you have the right to contribute under the project’s intended MIT terms. Final copyright and artwork approval is pending.

## Verify

```sh
pnpm typecheck
pnpm e2e:typecheck
pnpm test
pnpm build
cargo test --locked --manifest-path src-tauri/Cargo.toml
cargo clippy --locked --manifest-path src-tauri/Cargo.toml --lib --tests -- -D warnings
cargo build --locked --manifest-path src-tauri/Cargo.toml --example release_probe
cargo fetch --locked --manifest-path src-tauri/Cargo.toml
rustup component add rust-docs
node scripts/notices.mjs --check
node --test scripts/notices.test.mjs scripts/release/manifest.test.mjs scripts/release/linux-home.test.mjs scripts/prune-sidecar-vendor.test.mjs
git diff --check origin/main
pnpm e2e:docker
```

Run Prettier and Rustfmt on changed files. Lint workflows with `actionlint`. If global commit signing interferes with temporary checkout tests, apply `GIT_CONFIG_GLOBAL=/dev/null` to that Rust test invocation only. Do not change your Git settings. Check the logs for skipped tests. Signed-in scheduler and credential probes are separate from routine tests.

On macOS or Linux, run `cargo run --locked --manifest-path src-tauri/Cargo.toml --example update_fixture` in a graphical test session. Use `xvfb-run -a` on a headless Linux builder. This debug-only probe checks signed loopback metadata, replaces inert files under a temporary directory and restarts itself. The application profile, installed copy and release channels remain untouched.

For release work use [packaging](docs/v1/PACKAGING_1_0.md) and [installed verification](docs/v1/INSTALLED_1_0.md). No release credentials are needed. The SDK sidecar is historical and excluded from the app.

## Send a pull request

Describe the user-visible change, scope, verification environment, negative cases and remaining gaps. Include screenshots with synthetic data for visible changes. Separate simulated, skipped and real behavior. Never attach binaries, signing material, tokens, personal screenshots, full databases, chat transcripts or unredacted logs. For a security issue use a private channel to the maintainers, such as private vulnerability reporting if enabled. Avoid public reproduction details until coordinated.

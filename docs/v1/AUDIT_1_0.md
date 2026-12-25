# Release audit at 7b25551

[PR #49](https://github.com/cstuncsik/unified-agentic-workspace/pull/49) merged into a clean origin/main. Reproduced locally on macOS arm64 with the frozen install, both TypeScript checks, 143 frontend tests, 372 Rust tests and three headless tests. The separate keychain and scheduler probes are opt-in. The [0.9 evidence](VERIFICATION_0_9.md) covers 54 Linux desktop cases and one-shot scheduler wakes. None of that establishes an installed 1.0 result.

| Release gate | Baseline and risk | Repeatable check for the candidate |
| --- | --- | --- |
| License and rights | MIT in the PRD, no root license, Rust author placeholder. Font, icon, WASM, renderer, native and installer terms need review. | Rebuild the inventory from both locks and distributed assets. Compare packaged notices, review source offers and confirm attribution. |
| Installers and signing | [Tag workflow](https://github.com/cstuncsik/unified-agentic-workspace/blob/7b25551/.github/workflows/release.yml) creates draft releases, reads signing secrets, accepts missing manifests and suggests bypassing trust prompts. Sidecar resources already absent. | Rehearse with disposable keys on disposable runners. Inspect formats, CPU slices, identifiers, notices, microphone entitlement and absence of SDK. Check OS trust, notarization, detached signatures, provenance and digest separately. |
| Legacy and channels | The renderer updater was disconnected, absent from Rust and capabilities, with updater artifacts disabled. A generic GitHub asset could reach 0.1 clients. | Verify each signed manifest, channel, key and installer combination including rejection, interruption, retry and restart. Keep ordinary developer builds disconnected. |
| Data and recovery | Same identifier io.n8n.uaw. App data moves under v1, keychain service suffix .v1, fresh SQLite series through schema 12. Windows removal UI risks deleting the shared parent. | Compare populated legacy files, worktrees, credential namespace and v1 state through install, upgrade, failed update and uninstall. Reopen with no optional integrations. |
| Scheduled work | User launchd, Task Scheduler and systemd jobs store a path. A stale package or a conflicting registration can interfere during removal. | Quit, observe a recurring wake and one effect, move, upgrade, disable the last job, remove and check for leftovers. Repeat after sleep and login. |
| Product and accessibility | Prior WebDriver journeys used debug isolation. Release builds ignore UAW_TEST_DATA_DIR. Prior macOS preview timing varies with background scheduling. | Repeat all four [PRD journeys](PRD.md#what-should-feel-effortless) on installed packages in disposable systems. Inspect both themes, keyboard, scaling, large history, a screen reader, failure states and privacy. Run embedded preview probes separately. |

## Legacy feed, read-only observation

The [0.1.8 configuration](https://github.com/cstuncsik/unified-agentic-workspace/blob/v0.1.8/src-tauri/tauri.conf.json) points at `https://github.com/cstuncsik/unified-agentic-workspace/releases/latest/download/latest.json`. Its [renderer](https://github.com/cstuncsik/unified-agentic-workspace/blob/v0.1.8/src/App.vue) checks at startup and manually. Following the public redirects returned 0.1.8 with nine keys covering both Darwin CPUs, NSIS, AppImage, Debian and generic fallbacks. A matching 0.1.8 client sees no upgrade. Recheck without authentication before any channel change.

```sh
curl -fsSL https://github.com/cstuncsik/unified-agentic-workspace/releases/latest/download/latest.json | jq '{version, platforms: (.platforms | keys)}'
```

Keep 0.1.8 as GitHub's latest release. A future full 1.x release must explicitly opt out of latest designation and omit latest.json. Never copy a v1 manifest to the old path. Merely omitting the asset on a newly designated latest release would break old checks. See [GitHub release semantics](https://docs.github.com/en/rest/releases/releases), [historical updater](../superpowers/specs/2026-07-08-auto-updater-design.md) and [packaging design](../superpowers/specs/2026-06-28-packaging-release-ci-design.md). Preserve the existing tags and migrations.

The review used [Tauri updater behavior](https://v2.tauri.app/plugin/updater/), [macOS signing](https://v2.tauri.app/distribute/sign/macos/), [Windows signing](https://v2.tauri.app/distribute/sign/windows/), [AppImage compatibility](https://v2.tauri.app/distribute/appimage/), [Debian dependencies](https://v2.tauri.app/distribute/debian/) and [GitHub attestation guidance](https://docs.github.com/en/actions/concepts/security/artifact-attestations). See [verification](VERIFICATION_1_0.md) for measured outcomes.

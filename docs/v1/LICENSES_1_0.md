# License and distribution review

[Release audit](AUDIT_1_0.md) · [MIT draft](../../LICENSE) · [Third-party notices](../../THIRD_PARTY_NOTICES.txt) · [Verification](VERIFICATION_1_0.md)

**Publication blocked.** The [roadmap](IMPLEMENTATION_ROADMAP.md#10--open-source-release) specifies [MIT](https://opensource.org/license/mit). The baseline has no license file or explicit project copyright line. Its Rust author field contains a placeholder. The release owner must confirm the exact holder and year and the rights to license [UAW artwork](../../public/uaw.svg) and its [icon derivatives](../../src-tauri/icons/). Replace the draft header and placeholders in LICENSE only after confirmation. Neither the repository owner, a commit identity nor the app identifier establishes this attribution.

## Rebuild and inspect the notices

Use Node 22.18 or later, the pinned pnpm and Cargo from the repository root. The fetch includes all targets. No signing credentials, provider calls, running desktop or native cross-compilers are needed for this check.

```sh
pnpm install --frozen-lockfile
cargo fetch --locked --manifest-path src-tauri/Cargo.toml
node scripts/notices.mjs --check
node --test scripts/notices.test.mjs
```

Run `node scripts/notices.mjs --write` after changing a dependency or supplemental notice. Review every changed row and source pointer, commit the result, then repeat the checks. Preserve upstream text even if a package offers several licenses. The [generator](../../scripts/notices.mjs) normalizes whitespace, deduplicates text and uses short content hashes as lookup IDs. It rejects missing declarations or texts without a reviewed fallback. The tests verify references, hashes, target assignments, source links and resource mappings. The [rehearsal](../../scripts/release/packages.mjs) compares the installed files with the repository copies. Keep LICENSE and THIRD_PARTY_NOTICES.txt in every installer and update payload. Look in `UAW.app/Contents/Resources` on macOS, the installation directory on Windows and the application resources under `usr/lib` on Linux. On Debian use `dpkg-query -L uaw` to find the exact paths.

| Scope | What the candidate inventory measures |
| --- | --- |
| Native desktop | [Cargo tree](https://doc.rust-lang.org/cargo/commands/cargo-tree.html) with `tauri/custom-protocol` and normal edges, excluding proc macros, build and dev tools. 436 unique crates across macOS arm64 (301), macOS x64 (302), Windows x64 MSVC (307) and Linux x64 GNU (371). These are dependency graphs before linker pruning. |
| Frontend | 91 npm packages. The [production Vite configuration](../../vite.config.ts) runs in memory and records modules and assets from the UI, preview worker and both raw esbuild guests. 39 package versions appear directly, 50 more are conservative dependency entries and two supply build helpers. This covers prebundled inputs and may include unused code. The old Claude SDK vendor tree is outside these graphs and excluded from the bundle. |
| Embedded code and data | Inter and Newsreader WOFF2 files retain their [OFL](https://openfontlicense.org/open-font-license-official-text/) terms. Lucide includes Feather-derived icons. LinkeDOM, React, ReactDOM, Sucrase, Beautiful Mermaid and ELK.js run in the isolated preview path. The QuickJS WASM binary is embedded in the worker. The inventory includes the Tauri JS API's bundled tslib header, [SQLite 3.46.0](https://www.sqlite.org/copyright.html), the IANA 2025b time zone notice, AWS-LC and Fiat notices and Microsoft's static loader. |
| Builder and installer | Check each final artifact separately. The two lockfiles cannot describe libraries introduced by linuxdeploy, an installer stub, an OS runtime or the exact Rust standard library. The generated notices are an inventory for review and do not certify redistribution rights. |

The candidate check generated 349 distinct texts on macOS arm64 with Cargo 1.100.1 and Node 26.14.0. The first Linux rehearsal forced ANSI colors on Cargo’s duplicate marker. The scanner now requests plain output. Node 22.24.0 reproduced the file with `CARGO_TERM_COLOR=always` on macOS and an isolated, offline Debian arm64 container. Both macOS notice tests and all three tests on an offline Debian arm64 fixture passed. The Linux-only test classifies exact, changed and unknown ELF files and skips symlinks in the image. A separate fixture also matched a dereferenced zlib library to its installed source package. See [release evidence](VERIFICATION_1_0.md) for the actual installers.

## Sources outside package root licenses

The [supplemental files](../../scripts/notice-sources/) preserve terms absent from the package root or belonging to embedded components. For crates, verify the version in Cargo.lock and the revision in the published crate's `.cargo_vcs_info.json`. For npm, compare the registry's `gitHead` and the integrity in pnpm-lock.yaml.

| Component | Upstream evidence |
| --- | --- |
| alloc-stdlib 0.2.2 and 0.3.0 | Identical Dropbox BSD notices at [6032b6a9](https://github.com/dropbox/rust-alloc-no-stdlib/blob/6032b6a9b20e03737135c55a0270ccffcc1438ef/LICENSE) and [0a81fd69](https://github.com/dropbox/rust-alloc-no-stdlib/blob/0a81fd6928ea3b33c8cd484aa4575d50ffb98012/LICENSE). |
| dasp_sample, dlopen2, mac-notification-sys | [RustAudio](https://github.com/RustAudio/sample/blob/97c3bb9b2363c0b46ac1633858bf1054fd02a980/LICENSE-MIT), [dlopen2](https://github.com/OpenByteDev/dlopen2/blob/cc80e4a0a90d499b677fdf7743699b4b3a43a989/LICENSE) and [mac-notification-sys](https://github.com/h4llow3En/mac-notification-sys/blob/deb559683962d314a7693478476bf8d052efa84e/LICENSE-MIT) MIT texts. |
| uuid-simd and vsimd | [SIMD workspace](https://github.com/Nugine/simd/blob/d74c030d9dc4f3cae02146d1f497ff62726ef09a/LICENSE). |
| objc2, block2 and dispatch2 | Identical [workspace note](https://github.com/madsmtm/objc2/blob/8852b424193ca41602281b3d7540d7c8ed51e49a/LICENSE.md) at b4167b58, 8852b424, 7b1abfd7 and 8d214f54. Includes the upstream author's SDK caveat. |
| webview2-com and webview2-com-sys | [Rust bindings](https://github.com/wravery/webview2-rs/blob/b74dc5e2b394044bea5191052868ce7a106c202c/LICENSE) and [SDK selection](https://github.com/wravery/webview2-rs/blob/b74dc5e2b394044bea5191052868ce7a106c202c/crates/update-bindings/src/main.rs). The static loader matched `build/native/x64/WebView2LoaderStatic.lib` in [Microsoft.Web.WebView2 1.0.3650.58](https://www.nuget.org/packages/Microsoft.Web.WebView2/1.0.3650.58) byte-for-byte by SHA-256. The generator checks the hash and includes the NuGet LICENSE.txt. |
| saxes, Vue devtools API and Feather | [saxes including its predecessor](https://github.com/lddubeau/saxes/blob/211fa0ebec9b628affc09219199639887174bfc3/LICENSE), [Vue devtools](https://github.com/vuejs/vue-devtools/blob/df6ab6bb7791a7a525a97990de73b3ea5e9a1941/LICENSE) and [Feather](https://github.com/feathericons/feather/blob/3dc050d97405062eba78aa57115c0a15c63abdaa/LICENSE). |
| QuickJS WASM | The npm single-file variant includes the wrapper and [QuickJS engine](https://github.com/bellard/quickjs/blob/f1139494d18a2053630c5ed3384a42bb70db3c53/LICENSE) notices. Its [build recipe](https://github.com/justjake/quickjs-emscripten/blob/df4efb9ef2cb25c417ecb57986da462d11b244ed/packages/variant-quickjs-singlefile-browser-release-sync/Makefile) pins [Emscripten 5.0.1](https://github.com/emscripten-core/emscripten/blob/5.0.1/LICENSE) and its [musl copy](https://github.com/emscripten-core/emscripten/blob/5.0.1/system/lib/libc/musl/COPYRIGHT). |

## Remaining distribution checks

- Resolve the UAW attribution above. Confirm [@relements/core 1.0.0](https://www.npmjs.com/package/@relements/core/v/1.0.0) attribution with the maintainer. Its README identifies Renascent Elements and MIT, but the package and matching repository tag omit a copyright line and LICENSE. The generated notice preserves that qualification. Review the objc2 SDK caveat against the accepted [Apple terms](https://www.apple.com/legal/sla/docs/xcode.pdf).
- Verify continuing source availability under [EPL 2.0](https://www.eclipse.org/legal/epl-2.0/) and [MPL 2.0](https://www.mozilla.org/en-US/MPL/2.0/). The notices point to the [elkjs 0.11.1 source and build instructions](https://github.com/kieler/elkjs/tree/572e73323791d05f09b0815ff639af2b67f202ab), [ELK Java sources](https://github.com/eclipse-elk/elk/tree/v0.11.0) and [option-ext 0.2.0 source](https://static.crates.io/crates/option-ext/option-ext-0.2.0.crate), whose SHA-256 matched Cargo.lock. Confirm the exact Java revision and generated worker dependencies with upstream. Retain matching source, changes, build instructions, notices and a durable means for recipients to obtain them before distributing. DOMPurify is used under its Apache-2.0 option.
- Use the [Rust resource map](../../scripts/release/rust-notices.mjs) on the final builder too. The rehearsal copies the active toolchain’s `COPYRIGHT-library.html` and adjacent license texts to `rust/` inside each bundle. It compares their digests after installation or extraction. A direct developer build omits this overlay. Review generated code, platform SDKs and linked runtimes outside the two package managers. Confirm [NSIS and plugin terms](https://nsis.sourceforge.io/License), compression, WebView2 bootstrapper and runtime provisioning against the final installer.
- For AppImage, run the following on the disposable Debian-family builder with the locally built image. The [inspector](../../scripts/appimage-notices.mjs) records each extracted ELF path and SHA-256 plus matching binary package, source version and copyright hash. A filename match with different bytes, for example after an rpath change, remains open. Review missing and ambiguous origins. Also inspect the outer runtime, AppRun, scripts, symlinks, installed fonts, translations and other data. Copy the applicable copyright files and referenced license texts into the distribution and arrange corresponding source and relinking where required. Repeat after repackaging. A CI inventory alone does not deliver these materials to recipients.

```sh
"$appimage" --appimage-extract
node scripts/appimage-notices.mjs squashfs-root
find squashfs-root -type l -o -type f
```

### AppImage origin review

The [Ubuntu 24.04.5 x64 rehearsal](https://github.com/cstuncsik/unified-agentic-workspace/actions/runs/51654963590/job/159669954261) found 165 regular ELF files inside the image. **164 still require origin review.** The job records one JSON object per file. Its successful exit confirms that inspection ran.

| Count | Evidence | Next check |
| ---: | --- | --- |
| 1 | `libgiognutls.so` matched `glib-networking:amd64` version `2.80.0-1build1` by SHA-256. | Retain its copyright file, license texts and applicable source. |
| 162 | Each had exactly one same-name candidate with a different SHA-256. These include 17 GTK, 14 GdkPixbuf and 5 WebKitGTK files. | Record the actual input path and hash before bundling. Replay the recorded packaging steps, including any RPATH or stripping changes, on a copy of that input with the same tool versions. Compare the entire output by SHA-256. Keep differences open even if the ELF build ID matches. |
| 2 | `AppRun.wrapped` and `usr/bin/uaw` had no same-name package candidate. | Trace the launcher to its bundler input and terms. Reconcile UAW with the release build and transformations. |

Across the 163 named matches, the log identifies 110 candidate binary packages from 83 source packages. Every candidate had a copyright file. Archive the verified files and sources by exact version on the final builder before it is discarded. The outer AppImage runtime and non-ELF content are outside these counts.

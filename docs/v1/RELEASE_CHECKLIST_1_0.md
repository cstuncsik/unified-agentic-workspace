# Candidate review and rollback

[Platform evidence](VERIFICATION_1_0.md) · [Rights review](LICENSES_1_0.md) · [Packaging procedure](PACKAGING_1_0.md) · [User recovery](USER_GUIDE_1_0.md#back-up-and-restore)

The current workflow rehearses installations. It has no route to publication. A green check is evidence for its logged assertions only. Keep a signed review record for the exact source revision, hashes, reviewer, date and target environment of each completed check. Recheck anything affected by a subsequent change.

## Before requesting a release

- [ ] Confirm the exact copyright holder and year and the rights to license the UAW mark, artwork and icon derivatives. Finalize the MIT license. Review notice coverage for the embedded renderer, native libraries and actual installers, supply source and relinking materials as applicable and verify the final copies.
- [ ] Review the source revision, migrations, destination prompts, permission boundaries, data retention and sanitized release notes. Replace candidate warnings only after approval. Check that versions, bundle numbers, Linux package ordering, identifiers and account services agree. Preserve 0.1.8 and the earlier tags.
- [ ] Run [the contributor checks](../../CONTRIBUTING.md#verify), three native rehearsals and the [installed journeys](INSTALLED_1_0.md). Confirm the final revision's CI results, test counts, explicit skips, temporary job cleanup and absence of uploaded installers or secrets. Inspect package contents, including AppImage system components, icon, license and resource files.
- [ ] Repeat all four [journeys](PRD.md#what-should-feel-effortless) in a fresh signed-in test account on every OS and architecture claimed. Use synthetic data and local services. Test an empty executable search path, unavailable credentials, offline destinations, cancellation, interruption after an effect and recovery without replay.
- [ ] Install alongside a populated 0.1.8 fixture. Compare bytes and timestamps and exercise a separate test OS credential. Verify the new profile and inspect the legacy folder. Upgrade between trusted previews, reject damaged downloads and restore both matching data and executable from an offline backup.
- [ ] Quit and wait for a real recurring wake. Verify one effect, continuation in chat, missed-run policy, pending decisions, sleep, reboot, sign-in, app move, upgrade and stale-copy protection. Disable the final schedule, uninstall, and verify no task, timer, plist, process or user file was removed in error or left behind by the fixture.
- [ ] Check keyboard-only flows, native screen readers, zoom and display scaling, readable contrast and narrow light and dark layouts. Include RTL, composed text, non-Latin fonts, translated labels, time zones and long histories. Check dictation permissions with a virtual microphone, shortcut conflict, Close, Quit, restart, notification privacy and quiet hours. Verify preview isolation and recovery in each webview.

## Approvals and trusted build

- [ ] Obtain explicit approval for the final release version, supported targets, channel, signing identities, protected build source and credential custodians. Keep PRs, dependency installation and third-party build scripts away from production keys. Confirm trusted public keys and recovery copies separately for preview and stable. Reject the 0.1.8 key. Grant no implicit permission to submit anything to Apple.
- [ ] With separate authorization, build from that approved revision, sign final platform files, obtain an accepted notarization result and staple macOS tickets. Verify Developer ID, entitlements, hardened runtime, Gatekeeper and Windows Authenticode chain, timestamp and publisher. Reverify the complete updater payloads. Treat prompts or untrusted publishers as blockers.
- [ ] Verify the final update signatures under the correct independent trust root, signed manifest, release notes, five platform mappings and SHA-256 inventory using [the offline procedure](PACKAGING_1_0.md#production-checks-after-separate-authorization). Verify provenance against the approved repository, commit and workflow identity on each final asset. No rehearsal key or rehearsal manifest may be promoted.
- [ ] Test in-app updates from a previously trusted package in a private environment. Confirm progress, interruption, retry, invalid signature, wrong channel, stale version, unavailable feed and a successful restart. Check that a busy session cannot lose drafts, approvals or active work. Verify active scheduler paths afterward.
- [ ] Record explicit release-owner approvals for merge, tag, public binary distribution, release publication and each feed change. Keep GitHub's latest designation on 0.1.8. No v1 release may contain a generic latest.json. Confirm the old URL and both proposed v1 paths independently before and after an approved rollout.

## Stop and roll back

1. Stop promotion if any hash, identity, channel, gate or migration is wrong. Preserve the affected version, logs with secrets removed and signed evidence. Do not retry an uncertain side effect.
2. Identify affected targets and the last trusted package and manifest pair. With separate feed approval, withdraw the affected channel or restore the previous matching manifest and signature together. Verify the unaffected channels and the legacy endpoint. A client already on a higher version will not automatically downgrade.
3. For a key compromise, stop trusting releases from that key. Coordinate recovery through an independently verified installer, new trust root and explicit user communication. Never silently swap keys or reassign an existing version to different bytes.
4. Use a known-good compatible installer for recovery. With desktop and workers stopped, retain the affected profile and restore the matching backup separately if needed. Do not reverse SQLite migrations in place. Inspect external actions and pending decisions before enabling any schedule. Repeat the gate on the corrected candidate.

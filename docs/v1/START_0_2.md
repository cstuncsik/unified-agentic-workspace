# UAW 0.2 kickoff prompt

Implement UAW 0.2 in this repository. Read `docs/v1/PRD.md`, `docs/v1/TECHNICAL_ARCHITECTURE.md` and the 0.2 section of `docs/v1/IMPLEMENTATION_ROADMAP.md` first. The original 0.1 brief is historical. The product decisions are settled. Give me a short implementation plan, then proceed through implementation and verification.

Check Git status and start from the current planning commit on top of 0.1.8. Preserve unrelated work. Keep Tauri 2, Rust, SQLite, Vue 3, TypeScript, Pinia and `@relements/core`.

1. Record the existing test baseline. Make sure the keychain CI probes each select one test. Use isolated fixtures and avoid touching personal data or credentials.
2. Separate Rust engine initialization from the GUI. Give the new profile its own database, migrations, config, credential namespace, transcripts and worktree paths. Leave all legacy data intact. Route `--run-due` to a headless no-op before Tauri startup or shell discovery.
3. Launch straight into a polished, Claude Desktop-inspired empty conversation with UAW branding. Build a collapsible sidebar, centered composer, contextual right panel and working Settings. Preserve 0.1.8 agent and terminal settings. Support keyboard navigation and light and dark themes.
4. Remove the old inbox, board and dispatch flow from navigation and stop automatic checks and reviews on startup or replay. Preserve reusable Git, worktree, terminal, agent, artifact and keychain code and tests for later milestones.
5. Verify startup and restart against disposable legacy fixtures. The installed shell must work without a provider key, repository, Git, Node or coding CLI. Keep the roadmap's early feasibility checks isolated from production features. Provider chat starts in 0.3.

Run the relevant build, type checks, Rust tests and desktop smoke tests. Inspect the UI and include screenshots if available. Report changes, actual test results, any platform gaps and what remains for 0.3. Keep the work scoped to 0.2 and leave publishing and release tagging for a separate request.

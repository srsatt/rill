# Rill v0.1 alpha release plan

Status: new alpha update in progress; the earlier gate results below describe
the 2026-08-20 candidate and do not establish readiness of the current changes.

## New alpha update

The next candidate is `v0.1.0-alpha.3`. Its database baseline differs from
`v0.1.0-alpha.1`. Review the [database compatibility notes](alpha-release-notes.md#database-compatibility)
before testing an existing installation.

- Verify migration 6 with an existing alpha.2 database. Check that the
  original email sources still poll and that two filtered sources can share
  a connection. Check card selection in the playground and Unread Deck on mobile.
- Add the opt-in Hackernews Summarizator feed catalog and preserve its upstream
  metadata and license. Catalog selection uses upstream polling intervals;
  original age, per-poll, and title filters are not yet applied.
- Use the pinned Firecrawl extractor as a bounded fallback when Rill's normal
  article extraction produces too little text. See [the comparison](extraction-evaluation.md).
- Add an optional OpenAI Decisions classifier with per-source and per-reader
  filtering, cached audit records, token usage, and fail-open behavior. Private
  content requires an explicit operator opt-in. The public-feed
  [evaluation](decisions-evaluation.md) found the revised prompt retained all
  64 non-announcements in a limited public-feed holdout. Decisions filtering
  remains disabled by default pending validation for each reader's rules.
- Re-run all gates below on the final source state, including the real consumer
  path, database upgrade and restore, and a clean source build. Record the
  resulting evidence before publishing an alpha.

## Release shape

- Target tag: `v0.1.0-alpha.3`.
- Channel: GitHub prerelease.
- Contents: source archive and release notes. Do not publish architecture-specific binaries or a container image until CI builds and tests them on their target platforms.
- Configuration, database compatibility and plugin APIs may change before `v1.0.0`.

## Earlier candidate blockers — 2026-08-20

No known blockers. The public `srsatt/rill` repository exists, `origin` targets
it, official AGPL-3.0 text is present, metadata versions align at `0.1.0-alpha.1`, and
the tracked-file audit excludes local credentials, databases, build artifacts,
and test output.

Absence of hosted CI is accepted for this source-only prerelease. Local release gates and their exact results must be included in release notes.

## Local gate result — 2026-08-20

- Formatting, Clippy, all 147 Rust tests, typechecking, renderer verification, and all 10 browser tests pass.
- ScriptC coverage is 255/255 statements static with no dynamic remainder.
- Release build, packaged `rill doctor`, and deterministic resource measurement pass.
- Current measurements are recorded in [resource-measurements.md](resource-measurements.md) and [implementation-report.md](implementation-report.md).

## Gate 1 — repository and metadata

1. Add official AGPL-3.0 license text as `LICENSE`.
2. Confirm `0.1.0-alpha.3` remains aligned across workspace metadata and OpenAPI.
3. Review tracked files for `.env`, databases, model artifacts, screenshots, caches, and generated secrets.
4. Configure the intended personal GitHub repository as `origin`.
5. Verify effective Git author and GitHub authentication are `srsatt` before any commit, push, tag, or release mutation.

## Gate 2 — reproducibility

Run from a clean checkout with pinned dependencies:

```bash
pnpm --dir ui install --frozen-lockfile
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace --all-targets
pnpm --dir ui typecheck
cargo xtask verify-renderer
cargo xtask test-e2e
cargo xtask build-release
cargo xtask measure
```

Required results:

- ScriptC coverage remains 100% static with no dynamic remainder.
- Reader routes contain no client JavaScript.
- Browser suite has no console errors, failed assets, horizontal overflow, hover movement, or hydration replacement.
- `rill doctor` succeeds against packaged executable, renderer WASM, static assets, config, and a fresh database.
- Updated executable, renderer, client bundle, startup, and RSS measurements are recorded in `docs/resource-measurements.md` and `docs/implementation-report.md`.

## Gate 3 — release commit

1. Update implementation report with final typography, theme, performance, and measurement evidence.
2. Commit only reviewed source, tests, and documentation on `main`.
3. Push `main`; verify remote commit equals local `HEAD`.
4. Create and push annotated tag `v0.1.0-alpha.3` from that exact commit.

## Gate 4 — GitHub prerelease

Create prerelease notes containing:

- local-first Rust/SQLite architecture and static Solid/ScriptC renderer;
- supported RSS/Atom, Telegram preview, IMAP, streams, Reader mode, feedback, local ranking, and generic Favorite actions;
- exact verification and resource results;
- deployment/build links;
- Alpha limitations: no API/config stability promise, no automated key rotation, and real Telegram/IMAP/vendor/deployment checks remain environment-specific.

Attach no locally built binary unless its target platform was tested. GitHub's source archives are sufficient for this prerelease.

## Gate 5 — post-release verification

1. Verify GitHub release points to the annotated tag and intended commit.
2. Download the source archive into a clean temporary directory and run `cargo xtask build-release`.
3. Confirm README, deployment guide, security model, license, and release notes render correctly on GitHub.
4. Record release URL, tag, commit, and final gate results in the implementation report.

Release is complete only after remote tag, GitHub prerelease, clean-archive build, and documentation checks all pass.

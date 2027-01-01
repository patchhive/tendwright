# Release Checklist

This covers shared packages, shared crates and the standalone mirrors. To release a container
image, follow [Releasing the images](releasing.md).
[Product, package, and crate export workflow](product-export-workflow.md) explains the mirrors.

PatchHive releases are driven from the monorepo first, then mirrored into standalone repositories where appropriate.

## Suite Release Automation

For normal suite releases, prefer the shared runner:

```bash
./scripts/release-suite.sh
```

Start with a dry run when package versions, product exports, or CI state changed:

```bash
./scripts/release-suite.sh --dry-run
```

Non-dry-run publishing and mirror updates require a clean worktree, including
no untracked files, because every exported artifact comes from committed
`HEAD`. `--allow-dirty` is limited to local smoke/pack work when publishing,
package mirror sync, and product export are all explicitly skipped.

Shared npm package versions must be published before product export. The suite
runner enforces that order and each product export generates a standalone
lockfile used by `npm ci` in CI and Docker.

Shared package `repository.url` values must identify the canonical monorepo and
use `repository.directory` for their workspace path. npm provenance compares
that metadata with the publishing workflow and rejects standalone-mirror URLs.

The release runner compares each local packed tarball's SHA-1 with npm's
`dist.shasum`. A matching version with different content is a release failure,
not an already-published success; bump the immutable npm version. Package
versioning preserves monorepo `file:`, `link:`, and `workspace:` dependencies
instead of rewriting them to registry ranges.

Useful scoped runs:

```bash
./scripts/release-suite.sh --products hive-core --skip-publish
./scripts/release-suite.sh --products hive-core --skip-publish --skip-product-exports
./scripts/release-suite.sh --packages ui,product-shell --skip-products
./scripts/release-suite.sh --products review-bee,merge-keeper --skip-publish --skip-package-mirrors
```

The runner packs shared frontend packages, runs exported-product dependency smokes, publishes missing npm versions through the GitHub workflows, syncs package mirrors, exports selected product mirrors, and watches standalone CI. Use `--skip-product-exports` when you only want the packaged frontend smoke path. It pushes product mirrors with `--force-with-lease` by default because those repositories are exported mirrors of the monorepo.

**Check each product mirror for merged work first.** That push replaces the mirror's branch. It
does not notice a commit that someone merged there, so the commit is lost
([#151](https://github.com/patchhive/tendwright/issues/151)). Bring such work into the monorepo
before you export.

Before opening or merging release work, run:

```bash
./scripts/check-suite-drift.sh
```

The monorepo `Suite Drift` workflow runs the same guard in CI.

## RepoReaper Release

This releases the standalone mirror. To release RepoReaper's container image, follow
[Releasing the images](releasing.md) instead.

1. Confirm the monorepo is clean and `products/repo-reaper` is in the state you want to ship.
2. Run local verification:

```bash
cd products/repo-reaper/backend && cargo check --locked
cd ../frontend && npm run build
```

3. Commit and push the monorepo changes.
4. Export the standalone repo:

```bash
./scripts/export-product.sh repo-reaper repo-reaper main
```

5. Confirm the standalone `RepoReaper CI` workflow is green.
6. Tag the mirror:

```bash
./scripts/tag-release.sh repo-reaper v0.1.0 --standalone-only
```

That creates the tag `v0.1.0` in `patchhive/reporeaper`, and nothing in the monorepo.

Without `--standalone-only` the script also pushes the monorepo tag `repo-reaper/v0.1.0`. For a
product, that tag starts an image release, and publishes the image if its name is in
`APPROVED_IMAGES`. Tags of packages and crates, such as `ui/v0.1.0`, start no image release.

## Shared Package Release

`@patchhivehq/ui`, `@patchhivehq/product-shell` and `@patchhivehq/ai-models` are versioned here
and published to npm from here. Each has a standalone mirror for visibility and issues. The
steps are the same for all three:

| | UI | Product Shell | AI models |
| --- | --- | --- | --- |
| `<name>` in the commands | `ui` | `product-shell` | `ai-models` |
| Folder | `packages/ui` | `packages/product-shell` | `packages/ai-models` |
| Publish workflow | `Publish UI Package` | `Publish Product Shell Package` | `Publish AI Models Package` |
| Mirror | `patchhive/patchhive-ui` | `patchhive/product-shell` | `patchhive/ai-models` |

`@patchhivehq/ui` also keeps the few exports that other published PatchHive packages still need.

1. Bump the version. `patch` can also be `minor`, `major`, or an exact version such as `0.2.0`:

```bash
npm run version:<name> -- patch
```

To see the next version without changing any file:

```bash
npm run version:<name> -- patch --dry-run
```

2. Review the changed files:

- the package's own `package.json`
- `package-lock.json`
- any workspace `package.json` that asks for the package by version. Local `file:`, `link:` and
  `workspace:` dependencies stay as they are.

3. Commit and push the monorepo changes.
4. Run the package's publish workflow in `patchhive/tendwright`.

The package's `repository.url` must stay the monorepo, and its `repository.directory` must stay
its folder. npm checks both against the workflow that publishes, so the mirror cannot publish.

5. After npm has the new version, update the mirror. This makes one commit there:

```bash
npm run mirror:<name>
```

6. Confirm the mirror's CI is green.
7. Tag the release:

```bash
./scripts/tag-release.sh <name> v0.1.0
```

That creates the tag `<name>/v0.1.0` in the monorepo and `v0.1.0` in the mirror.

### Reset a mirror's history once

If a mirror still has the older subtree history, this replaces it with one fresh commit. It is a
forced push, and everything that was in the mirror's branch before is gone from it:

```bash
npm run mirror:<name>:reset
```

## AI Local Release

1. Confirm the monorepo is clean and `packages/ai-local` is in the state you want to ship.
2. Run local verification:

```bash
cd packages/ai-local
node --test test/*.test.js
node --check src/cli.js
node --check adapters/codex/auth.js
node --check adapters/codex/index.js
node --check adapters/copilot/index.js
cd rust-gateway && cargo test --locked && cargo clippy --all-targets --locked -- -D warnings
```

3. Commit and push the monorepo changes.
4. Sync the standalone mirror:

```bash
./scripts/sync-package-mirror.sh ai-local patchhive-ai-local main
```

5. Confirm `patchhive-ai-local CI` is green.
6. Tag the release:

```bash
./scripts/tag-release.sh ai-local v0.1.0
```

That creates:

- monorepo tag `ai-local/v0.1.0`
- standalone repo tag `v0.1.0` in `patchhive/patchhive-ai-local`

## Product Core Crate Release

1. Confirm the monorepo is clean and `crates/patchhive-product-core` is in the state you want to ship.
2. Run local verification:

```bash
cd crates/patchhive-product-core && cargo check --locked
cd ../../products/repo-reaper/backend && cargo check
cd ../../signal-hive/backend && cargo check
```

3. Commit and push the monorepo changes.
4. Sync the standalone mirror:

```bash
npm run mirror:product-core
```

   The crate this pushes cannot be built on its own yet
   ([#150](https://github.com/patchhive/tendwright/issues/150)). Product mirrors are not affected,
   because they carry their own copy.

5. Confirm `patchhive-product-core CI` is green.
6. Tag the release:

```bash
./scripts/tag-release.sh patchhive-product-core v0.1.0
```

That creates:

- monorepo tag `patchhive-product-core/v0.1.0`
- standalone repo tag `v0.1.0` in `patchhive/patchhive-product-core`

## Notes

- The monorepo remains the source of truth.
- Product repos can keep subtree-style history.
- Shared package repos should prefer clean mirror syncs.
- Shared crate repos should prefer clean mirror syncs too.
- Monorepo Rust packages use local path dependencies through the root Cargo
  workspace and share its lockfile. Export tooling rewrites those dependencies
  and generates strict standalone lockfiles for mirror builds.
- If you want to preview tags without pushing anything, use:

```bash
./scripts/tag-release.sh repo-reaper v0.1.0 --dry-run
```

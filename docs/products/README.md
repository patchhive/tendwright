# Tendwright Product Documentation

<p align="center">
  <img src="../assets/patchhive3.png" width="120" alt="Tendwright by PatchHive" />
</p>

These pages are written as GitHub-facing product docs. They explain what each
Tendwright product does, where its boundaries are, how to run it, and how it fits
into the wider suite.

Every specialist product can run on its own. HiveCore brings products
together through product-owned APIs; it does not replace standalone product operation.

## Product Index

| Product | Role | Docs |
| --- | --- | --- |
| RepoReaper | Autonomous patch and PR execution | [repo-reaper.md](repo-reaper.md) |
| SignalHive | Maintenance signal discovery | [signal-hive.md](signal-hive.md) |
| ReviewBee | PR review checklist extraction | [review-bee.md](review-bee.md) |
| TrustGate | Diff risk review and safety gating | [trust-gate.md](trust-gate.md) |
| RepoMemory | Durable repo knowledge and prompt context | [repo-memory.md](repo-memory.md) |
| FailGuard capability | Cross-cutting failure lessons and future guardrails | [failguard.md](failguard.md) |
| MergeKeeper | Merge readiness decisions | [merge-keeper.md](merge-keeper.md) |
| FlakeSting | Flaky CI detection | [flake-sting.md](flake-sting.md) |
| DepTriage | Dependency update prioritization | [dep-triage.md](dep-triage.md) |
| VulnTriage | Security finding prioritization | [vuln-triage.md](vuln-triage.md) |
| RefactorScout | Conservative refactor discovery | [refactor-scout.md](refactor-scout.md) |
| ReleaseSentry | Release readiness evidence | [release-sentry.md](release-sentry.md) |
| HiveCore | Suite control plane | [hive-core.md](hive-core.md) |

## Running one product alone

[Tendwright](../image-distribution.md) runs every product together, behind one sign-in. Each
product can also run by itself, and its page has the steps. These points apply to all of them
except HiveCore, whose page needs the other products.

### With Docker Compose

- **Set the key before the first start.** A request that comes through Docker never counts as
  local, so the page can't make the first key
  ([#103](https://github.com/patchhive/tendwright/issues/103)). `set-suite-api-key.sh` asks for a
  key and saves only its hash. Outside this repository, put the key's SHA-256 hash in the
  product's `…_API_KEY_HASH` setting yourself.
- **Give the data folder to the container's user.** On Linux, Docker creates `./data` as root. The
  backend runs as user 10001, so it then can't open its database
  ([#153](https://github.com/patchhive/tendwright/issues/153)).
- **Use an `.env` of its own.** After `scripts/migrate-unified-env.sh`, a product's `.env` is a link
  to the shared settings. Their address keeps the backend unreachable inside its container. Remove
  the link with `rm .env`, which leaves the shared file alone, and start from `.env.example`.

### From source

- **Settings:** the backend reads the `.env` in the repository's root, then the one in the folder it
  starts in. The root's values win. A key that you make on the page is saved in the root's file.
- **Page:** it calls Tendwright's backend on port 8100. `VITE_API_URL` points it at the product's own.

Never copy `.env.example` over an `.env` that exists. If that is a link, the copy replaces the
shared settings and every key in them, which is why the steps look first.

## Shared Expectations

- Products should be useful on their own.
- Product APIs should converge toward the shared contract in
  [../product-api-contract-v1.md](../product-api-contract-v1.md).
- Products should honor allowlist, denylist, and opt-out controls on every scan or
  check, not only in discovery.
- Write-capable products should prefer no action over weak output.
- Products should separate read-only scan actions from explicit fix actions; see
  [../suite-runs-and-fix-capabilities.md](../suite-runs-and-fix-capabilities.md).
- HiveCore should consume product-owned APIs rather than private databases.
- Product pages should list the same local ports and standalone mirror links as
  their product `README.md` files.
- Run `npm run check:suite-drift` after changing product docs, package
  versions, ports, theme keys, or standalone CI conventions.

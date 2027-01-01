# Suite Backend Architecture

Tendwright's specialist products run in one shared backend runtime while keeping
distinct product identities, workflows, safety boundaries, frontends, exports,
and evidence models.

**Status: built.**

The canonical implementation is `services/patchhive-backend/`. The
`patchhive/patchhive-unified-backend` repository was meant to be its mirror, but
`export-service.sh` refuses to update it until the service can be built on its own. See
[Service export](product-export-workflow.md#service-export-script). People install the backend
as an image: see [Image distribution](image-distribution.md).

## Current shape

```text
browser
        |
        v
patchhive-backend
  /                     -> HiveCore's pages
  /apps/<slug>/         -> each specialist's pages
  /api/products/<slug>  -> in-process product router
  /api/*                -> suite-owned auth, registry, policy, and orchestration
        |
        v
PATCHHIVE_DB_PATH
```

All eleven specialist engines and HiveCore run in this one process. An image serves their pages
too, and one sign-in opens them all: see [One sign-in](decisions/0002-one-sign-in.md). Each backend crate exposes the
same `init_runtime()` and `router()` used by both the suite runtime and its thin
standalone launcher. Product tables are namespaced in the shared SQLite file.

HiveCore is still a separate concern: it controls the others, and they never depend on its
code. [HiveCore architecture](hivecore-architecture.md) covers it.

## Product registry

Declarative manifests in
`services/patchhive-backend/registry/products/*.toml` own product identity,
route claims, capabilities, safety posture, credential requirements, health
contracts, and module paths. Adding or changing a route or capability requires
updating the manifest; product knowledge does not belong in backend `main.rs`.

`PATCHHIVE_PRODUCTS` selects enabled products. `all` enables the complete
registered suite; a comma-separated list creates a focused product runtime.

## Runtime contracts

- Product APIs live under `/api/products/<slug>`.
- Product routers apply shared API-key/service-token auth and rate limiting.
- Browser code receives no GitHub token, provider secret, service token, or
  launcher credential.
- The root `.env` is canonical. Product-local `.env` paths may only be
  compatibility symlinks.
- `PATCHHIVE_DB_PATH` is canonical in suite mode. A product DB variable may be
  a standalone compatibility override, not a second suite datastore.
- Important run phases and artifacts are persisted; live SSE alone is not run
  history.
- Run trigger and target selection are separate typed values.
- Product policy, scoring, evidence meaning, and report language stay
  product-owned.

## Shared and standalone launches

Suite mode runs all enabled specialists:

```bash
PATCHHIVE_PRODUCTS=all cargo run \
  --manifest-path services/patchhive-backend/Cargo.toml
```

A focused suite runtime uses the same binary:

```bash
PATCHHIVE_PRODUCTS=signal-hive cargo run \
  --manifest-path services/patchhive-backend/Cargo.toml
```

Exported product repositories may keep their thin launcher and product-owned
packaging. They must call the same library engine; they must not carry a forked
implementation of product behavior.

## Scheduling and orchestration

Product schedules use `patchhive_product_core::scheduling` so records, claims,
results, and suite-facing views stay consistent. Products still own payload
validation, authorization, execution, approval requirements, and safety copy.
A schedule never widens the underlying action boundary.

Suite dispatch uses advertised capabilities and a peer service credential.
Read-only and write-capable actions remain distinguishable. A configured
external policy dependency fails closed when it is required for a write.

## Storage

Suite-owned tables stay backend-owned. Product evidence tables use stable
product namespaces such as `signal_hive_*` and `repo_reaper_*`. Schema changes
remain deterministic, idempotent, and covered by migration tests. Back up the
SQLite file with matching WAL/SHM files before manual intervention.

## No-Proxy Product Migration Ladder

The completed integration order remains useful architectural history because it
documents how the risk surface grew:

1. MergeKeeper
2. ReleaseSentry
3. DepTriage
4. VulnTriage
5. FlakeSting
6. ReviewBee
7. TrustGate
8. RepoMemory
9. SignalHive
10. RefactorScout
11. RepoReaper

This ladder is complete, and HiveCore followed it. It is not an active migration checklist.

## Keeping It That Way

The migration is over. These are the rules that keep what it built. Open work is tracked in
[#182](https://github.com/patchhive/tendwright/issues/182).

### Prevent structural drift

- Keep product identity, route claims, capabilities, health contracts, and
  safety boundaries in `services/patchhive-backend/registry/products/*.toml`.
- Require every specialist backend to expose a reusable `init_runtime()` and
  `router()`; standalone `main.rs` files stay thin launchers over that engine.
- Require every specialist frontend at its canonical `frontend/` path to use
  `@patchhivehq/ui` and `@patchhivehq/product-shell`.
- Reject new `frontend-v2`, `frontend-v3`, and `frontend-legacy` specialist
  trees in suite drift checks.
- Keep one root `.env` and one `PATCHHIVE_DB_PATH`; product-local env files and
  databases are compatibility views, not independent state.

### Keep verification free of warnings

- Run formatting, locked checks, tests, and
  `cargo clippy --all-targets -- -D warnings` for changed Rust packages.
- Build every changed frontend and all shared-package consumers it affects.
- Keep suite drift, frontend dependency smoke tests, export validation, and
  Docker builds green.
- Treat CodeQL extraction-quality notices as genuine diagnostics. Improve build
  fidelity where possible and document upstream extractor limits rather than
  hiding warnings.

### Preserve evidence and safety contracts

- Persist all first-class findings produced inside a configured input scope;
  paginate complete retained evidence rather than truncating it after analysis.
- Keep run trigger (`operator`, `schedule`, `webhook`, `orchestration`) separate
  from target selection (`direct`, `discovery`).
- Enforce repository opt-outs, deny rules, trusted-test policy, existing-PR
  detection, product PR limits, and the suite ceiling before external writes.
- Only typed passed validation may produce a non-draft autonomous PR.
- Keep product decisions narrow: diff policy is not merge readiness, review
  quiet is not approval, and missing evidence is never proof of safety.

### Maintain shared seams

Extract a backend or frontend seam when the same stable behavior appears in two
products, before a third private copy lands. Good shared seams include auth,
rate limiting, SQLite pooling, startup diagnostics, schedules, repository
policy, GitHub transport, model discovery, shell layout, dashboard controls,
and progressive lists. Product scoring, evidence meaning,
report voice, and safety decisions remain product-owned.

### Exercise the real suite

The sandbox fixtures should cover read-only scans, degraded permissions,
history and detail retrieval, schedule execution, discovery, comment/status
publishing, held patches, rejected patches, validated draft delivery, and PR
lifecycle monitoring. Tests must be bounded, attributable, and safe to clean up.

### When it holds

- `npm run check:suite-drift` reports no structural drift.
- All active Rust and frontend verification is warning-free.
- A fresh product generated by `scripts/new-product.sh` starts with the
  canonical specialist UI and a unified-backend-mountable engine.
- Canonical docs contain no active specialist migration instructions.
- Standalone exports are reproducible from the monorepo without hand edits.

### What checks it

- `scripts/check-suite-drift.sh` validates canonical frontend and backend shape.
- `scripts/check-rust-packages.sh` verifies the registered Rust package set.
- Registry tests validate route ownership and product enablement.
- Shared frontend dependency smoke tests ensure specialist consumers resolve
  `ui` and product-shell consistently.
- Export checks prove standalone mirrors can be regenerated without hand edits.

The steady-state rule is simple: one specialist runtime, many honest product
faces, and no duplicate implementation paths.

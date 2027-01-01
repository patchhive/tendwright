# HiveCore by PatchHive

Control the PatchHive suite from one clear surface.

HiveCore is the PatchHive control plane. It shows what every product is doing, holds the repository rules, pull request budgets and approvals, turns mandates into discovery and guarded work, and can pause new work.

## Documentation

- Full product doc: [docs/products/hive-core.md](../../docs/products/hive-core.md)
- Product docs index: [docs/products/README.md](../../docs/products/README.md)
- Setting up a new Tendwright: [docs/first-run.md](../../docs/first-run.md)

> This README is the getting-started entry point. The full product doc carries the API reference, technical architecture, complete configuration reference, monitoring, deployment, and troubleshooting.

### Where to find what

| If you need… | See in the full doc |
| --- | --- |
| API endpoints and request/response shapes | `#api-endpoints` |
| Service layout and dependencies | `#technical-architecture` |
| Every configuration variable | `#configuration` |
| Health checks and metrics | `#monitoring` |
| Production deployment steps | `#deployment` |
| Symptom → cause → fix | `#troubleshooting` |
| How it relates to other products | `#related-products` |
| What is / isn't built yet | `#current-status` |

## Core Workflow

- keep the PatchHive product catalog visible in one place
- poll product-owned health, startup checks, capabilities, runs, and run details
- store suite-wide defaults and per-product endpoint overrides
- provision and store per-product service tokens server-side for protected reads and action dispatch
- adapt to already-running first-stack products and pair with them automatically when suite bootstrap is configured
- delegate local Docker start/stop control to `patchhive-launcher` instead of doing host control from the browser
- dispatch only advertised product actions through the shared capability contract
- report contract drift instead of hiding product API differences

## What It Covers Today

- suite overview with quick launch links
- live product health polling across the PatchHive product catalog
- product-owned run history surfaced through each product's `/runs` contract
- server-side product run detail drill-downs through each product's `/runs/:id` contract
- per-product contract drift reporting for health, startup checks, capabilities, run lists, and run detail support
- capability-driven action dispatch through advertised product actions
- persistent global defaults for topics, languages, repo guardrails, and operator notes
- per-product frontend/API overrides for subdomains or remote deployments
- per-product service-token provisioning under Fleet (`/control/#tokens`)
- Setup (`/control/#setup`), which shows missing credentials, pairs HiveCore with products, and runs smoke tests
- per-product service tokens stored server-side for protected `/runs` reads and action dispatch, with optional at-rest encryption via `HIVECORE_ENCRYPTION_KEY`
- shared PatchHive API-key bootstrap flow

## Quick Start

HiveCore's page needs Tendwright's backend, which runs HiveCore and the other products together.
To use it, run [Tendwright](../../docs/image-distribution.md). To work on it from source:

```bash
# Terminal 1, from the repository root
PATCHHIVE_PRODUCTS=all cargo run --manifest-path services/patchhive-backend/Cargo.toml

# Terminal 2, from the repository root
npm --prefix products/hive-core/frontend install
npm --prefix products/hive-core/frontend run dev
```

Frontend: `http://localhost:5183`
Backend: `http://localhost:8100`

Settings come from the `.env` in the repository's root. The `docker-compose.yml` and the program in
this folder start HiveCore's API alone, without the addresses that the page calls.

HiveCore's frontend has two pages in the shared design: Tendwright's front page, and every
other section at `/control/`. Generate the first local
API key from `http://localhost:5183`.

## Configuration

| Variable | Purpose |
| --- | --- |
| `PATCHHIVE_GITHUB_TOKEN_RO` | Suite-wide classic PAT. HiveCore uses it to see pull request outcomes, which free their slots, and the GitHub rate limit, which gates new work. Use `public_repo` for public repositories or `repo` for private repositories. |
| `HIVE_CORE_PR_RECONCILE_INTERVAL_SECONDS` | GitHub lifecycle reconciliation cadence for committed PR reservations, clamped to 30-3600 seconds (default 300). |
| `HIVE_CORE_FLEET_JOB_LEASE_SECONDS` | Durable fleet-launch lease renewed before each host-control phase, clamped to 60-3600 seconds (default 300). |
| `PATCHHIVE_OPT_OUT_LIST` | Set to `off` to stop reading the public opt-out list. Opt-outs already read still count. RepoReaper then writes only to repositories that its GitHub account administers. Shown as a warning in the startup checks |
| `PATCHHIVE_OPT_OUT_FEED_URL` | Read the list from this address instead |
| `PATCHHIVE_OPT_OUT_SYNC_KEY` | Sent only to `PATCHHIVE_OPT_OUT_FEED_URL`, for a registry's keyed feed |
| `HIVE_CORE_OPT_OUT_SYNC_INTERVAL_SECONDS` | How often any product reads the list, clamped to 30–3600 seconds |
| `HIVE_CORE_API_KEY_HASH` | Hash of HiveCore's own key when it runs alone. Inside Tendwright use `PATCHHIVE_SUITE_API_KEY_HASH`, or create the key on the page. |
| `HIVE_CORE_SERVICE_TOKEN_HASH` | Optional service-token hash for HiveCore as a machine caller. |
| `HIVE_CORE_DB_PATH` | SQLite path when HiveCore runs alone. `PATCHHIVE_DB_PATH` wins over it. |
| `HIVE_CORE_PORT` | Backend port when HiveCore runs alone. |
| `HIVE_CORE_CONDUCTOR_INTERVAL_SECS` | Time between background conductor ticks, which dispatch discovery for active mandates, clamped to 30-86400 seconds (default 300). |
| `HIVE_CORE_CONDUCTOR_LEASE_SECS` | Durable single-writer tick lease, clamped to 30-600 seconds. |
| `HIVE_CORE_CONDUCTOR_MAX_MANDATES_PER_TICK` | Active mandates considered per tick, clamped to 1-25. |
| `HIVECORE_ENCRYPTION_KEY` | Encrypts saved downstream product service tokens at rest in HiveCore SQLite and auto-migrates existing plaintext rows on boot. |
| `PATCHHIVE_LAUNCHER_URL` | Base URL for the local `patchhive-launcher` service that starts or stops products in containers of their own (default `http://localhost:8210`). |
| `PATCHHIVE_SUITE_BOOTSTRAP_SECRET` | Shared bootstrap secret HiveCore can use to rotate or provision downstream product service tokens automatically. |
| `PATCHHIVE_ALLOW_REMOTE_BOOTSTRAP` | Allows first-time key bootstrap from non-localhost clients. Keep unset for local use. |
| `RUST_LOG` | Rust logging level. |

Generate `HIVECORE_ENCRYPTION_KEY` with `openssl rand -hex 32` and keep it stable across restarts. Startup checks reject short values and obvious placeholders; changing or losing the key makes existing encrypted service tokens unreadable.

To reuse the same password across SignalHive, TrustGate, RepoReaper, and HiveCore, run `./scripts/set-suite-api-key.sh --stack first` from the monorepo root before starting the stack. For every PatchHive product, run `./scripts/set-suite-api-key.sh`. Once the hash is pre-seeded, HiveCore can be used through a subdomain without remote bootstrap.

Products inside patchhive-backend need no service token. For a product that runs elsewhere, Fleet (`/control/#tokens`) makes or rotates one. That needs a suite bootstrap authority: set `PATCHHIVE_SUITE_BOOTSTRAP_SECRET` for HiveCore and the products, or set `HIVECORE_ENCRYPTION_KEY` and let HiveCore make one, which reaches the products that it starts through the launcher. Without an authority, call `POST /products/:slug/provision-service-token` with a one-time `operator_api_key`. HiveCore stores only the returned service token, and encrypts it at rest when `HIVECORE_ENCRYPTION_KEY` is configured. Operator login credentials are not persisted. A saved product API key works for reads, but not for actions that need a scope. Legacy service-token hashes are limited to `runs:read` until they are rotated into scoped records.

## Product Registry Defaults

HiveCore starts with built-in localhost defaults for the current PatchHive suite:

- RepoReaper: frontend `http://localhost:5173`, API `http://localhost:8000`
- SignalHive: frontend `http://localhost:5174`, API `http://localhost:8010`
- TrustGate: frontend `http://localhost:5175`, API `http://localhost:8020`
- RepoMemory: frontend `http://localhost:5176`, API `http://localhost:8030`
- ReviewBee: frontend `http://localhost:5177`, API `http://localhost:8040`
- MergeKeeper: frontend `http://localhost:5178`, API `http://localhost:8050`
- FlakeSting: frontend `http://localhost:5179`, API `http://localhost:8060`
- DepTriage: frontend `http://localhost:5180`, API `http://localhost:8070`
- VulnTriage: frontend `http://localhost:5181`, API `http://localhost:8110`
- RefactorScout: frontend `http://localhost:5182`, API `http://localhost:8090`
- HiveCore: frontend `http://localhost:5183`, API `http://localhost:8100`
- ReleaseSentry: frontend `http://localhost:5184`, API `http://localhost:8120`

Inside patchhive-backend these API addresses are not used: each product is at `/api/products/<slug>` of that server. In the Tendwright image, its page is at `/apps/<slug>/`.

If you run products on subdomains or remote hosts, save the new targets in the Products list under Controls (`/control/#controls`). Those overrides persist in the HiveCore SQLite database.

HiveCore does not read product databases. It uses product-owned APIs and saved product service tokens, so each product remains independently runnable and keeps ownership of its own run history and validation.

## Safety Boundary

HiveCore is a control plane, not a replacement runtime for products. It does not read private product databases, bypass product auth, or dispatch destructive actions. Each product remains standalone.

## HiveCore Fit

HiveCore is the suite fit layer. It brings standalone products into one operator surface for health, launch links, shared defaults, run history, action dispatch, and contract drift. Deeper orchestration should build on shared product APIs, not private implementation shortcuts.

## Standalone Repository

HiveCore should be developed in the PatchHive monorepo first. The standalone [`patchhive/hivecore`](https://github.com/patchhive/hivecore) repository should mirror this directory rather than becoming a second source of truth.

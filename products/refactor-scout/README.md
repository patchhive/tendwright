# RefactorScout by PatchHive

RefactorScout surfaces evidence-ranked structural review candidates before code quality drift turns expensive.

It is a read-only scouting product inside PatchHive: a product that looks for cleanup work with a favorable safety-to-value ratio so teams can improve structure without bundling those changes into larger feature or bug-fix moments.

## Documentation

- Full product doc: [docs/products/refactor-scout.md](../../docs/products/refactor-scout.md)
- Product docs index: [docs/products/README.md](../../docs/products/README.md)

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

- point RefactorScout at a local repository path inside an allowed root, or a public GitHub repo such as `owner/repo`
- walk the repo without mutating anything
- remove any temporary GitHub clone after the scan finishes
- rank structural review candidates such as oversized runtime modules, long functions, and repeated string usage
- save scan history so recurring cleanup pressure is visible over time
- schedule a target repo for repeated read-only inspection, using either an
  allowed local path or public GitHub repository
- schedule autonomous GitHub discovery with bounded query/topic/language
  inputs and a cooldown that prevents the same schedule from repeatedly
  selecting one repository
- copy or reload the ranked queue when it is time to schedule cleanup work

## Quick Start

### Docker

```bash
[ -e .env ] || cp .env.example .env
../../scripts/set-suite-api-key.sh --products refactor-scout --no-suite   # asks for the key you sign in with
mkdir -p data && sudo chown 10001:10001 data   # the container runs as this user
echo "REFACTOR_SCOUT_ALLOW_REMOTE_FS=true" >> .env   # without it, Docker's requests can't start a scan
docker compose up --build
```

[Running one product alone](../../docs/products/README.md#running-one-product-alone) explains the
extra steps, and how to set the key outside this repository.

Frontend: `http://localhost:5182`
Backend: `http://localhost:8090`

### Split Backend and Frontend

```bash
# Terminal 1
cd backend
[ -e .env ] || cp ../.env.example .env
cargo run

# Terminal 2
cd frontend
npm install
VITE_API_URL=http://127.0.0.1:8090 npm run dev
```

## Configuration

| Variable | Purpose |
| --- | --- |
| `PATCHHIVE_GITHUB_TOKEN_RO` | Suite-wide classic PAT with `public_repo`, used to search GitHub in discovery runs. Cloning never uses it, so private repositories can't be scanned. |
| `REFACTOR_SCOUT_API_KEY_HASH` | Pre-seeded SHA-256 hash, in hex, of the API key. Otherwise generate the first local key from the UI. |
| `REFACTOR_SCOUT_SERVICE_TOKEN_HASH` | Pre-seeded SHA-256 hash, in hex, of a service token. Such a token can only read runs ([#265](https://github.com/patchhive/tendwright/issues/265)); to start scans, generate one via `POST /auth/generate-service-token`. |
| `REFACTOR_SCOUT_DB_PATH` | SQLite path for scan history. |
| `REFACTOR_SCOUT_PORT` | Backend port for split local runs. |
| `REFACTOR_SCOUT_ALLOWED_ROOTS` | Colon-separated filesystem roots that may be scanned. Local scans are refused until this is set. |
| `REFACTOR_SCOUT_ALLOW_REMOTE_FS` | Set to `true` to let signed-in callers that are not on localhost start scans, GitHub scans included. Needed with Docker. |
| `REFACTOR_SCOUT_CLONE_TIMEOUT_SECS` | Optional timeout for temporary public GitHub clones. Defaults to 120 seconds. |
| `PATCHHIVE_ALLOW_REMOTE_BOOTSTRAP` | Allows first-time key bootstrap from non-localhost clients. Keep unset for local use. |
| `RUST_LOG` | Rust logging level. |

RefactorScout scans local filesystem paths and public GitHub repositories. GitHub repo inputs are cloned into a temporary directory, scanned, and removed after the scan. By default only localhost callers can start a scan, even when API-key auth is enabled. With Docker, set `REFACTOR_SCOUT_ALLOW_REMOTE_FS=true`.

## Unified Backend

RefactorScout's engine is mounted in-process by `services/patchhive-backend`.
The standalone backend and unified runtime use the same library, routes, SQLite
history, auth, filesystem guardrails, and temporary-clone lifecycle.

When launching from the monorepo root, use the canonical suite database from
the root `.env` instead of creating another product-local database:

```bash
mkdir -p data
PATCHHIVE_DB_PATH="$PWD/data/patchhive.db" \
PATCHHIVE_PRODUCTS=refactor-scout \
cargo run --manifest-path services/patchhive-backend/Cargo.toml
```

The mounted API prefix is
`http://127.0.0.1:8100/api/products/refactor-scout`.

## UI

RefactorScout's frontend lives in `frontend/`:

```bash
cd products/refactor-scout/frontend
npm install
npm run dev
```

It connects to the in-process API by default at
`http://127.0.0.1:8100/api/products/refactor-scout`. Its tabs are Refactor map,
History, Controls (schedules, presets, repository lists, service token), Checks
and Scan settings.

## Safety Boundary

RefactorScout is trying to answer one narrow question well:

Where is the safest cleanup work hiding right now?

That means the product should prefer:

- read-only analysis before automation
- explicit filesystem allowlists
- small, explainable heuristics over magic scores
- queues that help humans schedule refactors, not surprise them with code changes

It does not rewrite code, apply codemods, open pull requests, or scan outside configured filesystem boundaries.

Future write-capable refactor PRs should stay behind an explicit action such as `Create refactor PR`: scan first, select a lead, branch in an isolated clone, run tests, pass TrustGate, then open a clearly attributed PatchHive PR. A normal scan should remain read-only.

## HiveCore Fit

HiveCore can surface RefactorScout health, capabilities, run history, and conservative cleanup opportunities. RefactorScout stays standalone and scan-first; HiveCore should not expand filesystem access beyond the product's own guardrails.

## Standalone Repository

RefactorScout should be developed in the PatchHive monorepo first. The standalone [`patchhive/refactorscout`](https://github.com/patchhive/refactorscout) repository is an exported mirror of this directory rather than a second source of truth.

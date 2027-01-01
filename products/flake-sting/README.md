# FlakeSting by PatchHive

FlakeSting spots flaky CI patterns before unreliable checks erode team trust.
It reads recent GitHub Actions history, looks for test-like jobs and steps
that both fail and pass on the same code, and turns that churn into a ranked
queue of likely flaky problems so teams can focus on the unstable parts of
their delivery pipeline.

The web page lives in `frontend/` and, by default, calls the unified backend at
`/api/products/flake-sting`.

## Documentation

- Full product doc: [docs/products/flake-sting.md](../../docs/products/flake-sting.md)
- Product docs index: [docs/products/README.md](../../docs/products/README.md)

> This README is the getting-started entry point. The full product doc carries the API reference, technical architecture, complete configuration reference, monitoring, deployment, and troubleshooting.

### Where to find what

| If you need… | See in the full doc |
| --- | --- |
| API endpoints and request/response shapes | `#api-endpoints` |
| Unified backend mode and shared module mounting | `#unified-backend-mode` |
| Service layout and dependencies | `#technical-architecture` |
| Every configuration variable | `#configuration` |
| Health checks and metrics | `#monitoring` |
| Production deployment steps | `#deployment` |
| Symptom → cause → fix | `#troubleshooting` |
| How it relates to other products | `#related-products` |
| What is / isn't built yet | `#current-status` |

## Core Workflow

- read recent workflow runs and jobs for a target repository
- detect tests that fail and pass on the same code, instead of treating every red build the same
- score unstable jobs and steps into a practical flaky queue
- surface runner hints, rerun pressure, and direct evidence links
- compare each scan to the previous comparable run so teams can see whether flake pressure is rising or improving

## Quick Start

### Docker

```bash
[ -e .env ] || cp .env.example .env
../../scripts/set-suite-api-key.sh --products flake-sting --no-suite   # asks for the key you sign in with
mkdir -p data && sudo chown 10001:10001 data   # the container runs as this user
docker compose up --build
```

[Running one product alone](../../docs/products/README.md#running-one-product-alone) explains the
extra steps, and how to set the key outside this repository.

Frontend: `http://localhost:5179`
Backend: `http://localhost:8060`

### Split Backend and Frontend

```bash
# Terminal 1
cd backend
[ -e .env ] || cp ../.env.example .env
cargo run

# Terminal 2
cd frontend
npm install
VITE_API_URL=http://127.0.0.1:8060 npm run dev
```

## Configuration

| Variable | Purpose |
| --- | --- |
| `PATCHHIVE_GITHUB_TOKEN_RO` | Suite-wide classic PAT for GitHub reads. Use `public_repo` for public repositories or `repo` for private repositories. |
| `FLAKE_STING_API_KEY_HASH` | Optional pre-seeded app auth hash. Otherwise generate the first local key from the UI. |
| `FLAKE_STING_SERVICE_TOKEN_HASH` | Service-token record for HiveCore or other PatchHive product callers, saved by `/auth/generate-service-token`. A hash set by hand only lets its token read runs. |
| `FLAKE_STING_DB_PATH` | SQLite path for flaky scan history. |
| `FLAKE_STING_PORT` | Backend port for split local runs. |
| `RUST_LOG` | Rust logging level. |

FlakeSting works best with a classic GitHub token. GitHub Actions read
access is the main requirement for the MVP. When auth is not yet configured, the
first API key (and service token) can be bootstrapped from localhost; once set,
it must be supplied on protected calls.

## Unified Backend

FlakeSting's product engine is mounted in-process by
`services/patchhive-backend`. The page defaults to:

```text
http://127.0.0.1:8100/api/products/flake-sting
```

The standalone backend is a thin launcher around the same shared product
module.

## Safety Boundary

FlakeSting is intentionally read-only. It does not rerun workflows, edit CI
configuration, mark checks, or suppress failures. It explains where CI signal
looks unstable so humans and downstream PatchHive products can treat that
signal with the right level of trust.

## HiveCore Fit

HiveCore can surface FlakeSting health, capabilities, run history, and CI-trust
pressure. Longer term, MergeKeeper and other products can use FlakeSting output
to avoid over-trusting flaky checks.

## Standalone Repository

The PatchHive monorepo is the source of truth for FlakeSting development. The
standalone [`patchhive/flakesting`](https://github.com/patchhive/flakesting)
repository is an exported mirror of this directory.

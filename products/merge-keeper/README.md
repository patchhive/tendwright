# MergeKeeper by PatchHive

MergeKeeper turns pull request merge pressure into a clear readiness call. The frontend lives in `frontend/` and targets the in-process unified-backend route at `/api/products/merge-keeper`.

It reads a pull request the way a strong reviewer or engineering lead would: what is still blocked, what is risky, what is merely waiting, and what is actually ready? Then it returns a simple state such as `ready`, `hold`, or `blocked` with the reasons behind that decision.

## Documentation

- Full product doc: [docs/products/merge-keeper.md](../../docs/products/merge-keeper.md)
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
| Making it a required check | `#use-it-as-a-required-check` |
| Symptom → cause → fix | `#troubleshooting` |
| How it relates to other products | `#related-products` |
| What is / isn't built yet | `#current-status` |

## Core Workflow

- fetch pull request metadata, reviewer decisions, review-thread pressure, and check health
- convert that into a single merge-readiness state
- show blockers and hold-level warnings clearly
- optionally fold in ReviewBee, TrustGate, and RepoMemory context
- keep the result visible inside GitHub through comments and check-style output

## Quick Start

### Docker

```bash
[ -e .env ] || cp .env.example .env
../../scripts/set-suite-api-key.sh --products merge-keeper --no-suite   # asks for the key you sign in with
mkdir -p data && sudo chown 10001:10001 data   # the container runs as this user
docker compose up --build
```

[Running one product alone](../../docs/products/README.md#running-one-product-alone) explains the
extra steps, and how to set the key outside this repository.

Frontend: `http://localhost:5178`
Backend: `http://localhost:8050`

### Split Backend and Frontend

```bash
# Terminal 1
cd backend
[ -e .env ] || cp ../.env.example .env
cargo run

# Terminal 2
cd frontend
npm install
VITE_API_URL=http://127.0.0.1:8050 npm run dev
```

The UI lives in `frontend/`.

## Configuration

| Variable | Purpose |
| --- | --- |
| `PATCHHIVE_GITHUB_TOKEN_RO` | Shared classic PAT for PR, review, mergeability, and check reads. |
| `MERGE_KEEPER_GITHUB_TOKEN_RW` | Dedicated classic PAT for the commit status and the maintained comment. With it, webhook runs publish without asking, and other runs publish when asked. Native check runs require a GitHub App. |
| `MERGE_KEEPER_GITHUB_WEBHOOK_SECRET` | Optional signed webhook secret for refreshes. |
| `MERGE_KEEPER_PUBLIC_URL` | Optional public URL for links from GitHub artifacts back to saved runs. |
| `MERGE_KEEPER_REQUIRE_APPROVAL` | Optional default approval policy. Defaults to `true`; set `false` for repos where a clean/check-passing PR can be ready without review approval. API runs can override it, and the page always sends its own choice. |
| `MERGE_KEEPER_REQUIRE_CHECKS` | Hold a pull request on which no status or check run has reported, because one may still be on its way. Set `false` for repositories that have no checks. Defaults to `true`. |
| `PATCHHIVE_REVIEW_BEE_URL` / `PATCHHIVE_REVIEW_BEE_API_KEY` | Optional ReviewBee context. |
| `PATCHHIVE_TRUST_GATE_URL` / `PATCHHIVE_TRUST_GATE_API_KEY` | Optional TrustGate context. |
| `PATCHHIVE_REPO_MEMORY_URL` / `PATCHHIVE_REPO_MEMORY_API_KEY` | Optional RepoMemory merge expectations. |
| `MERGE_KEEPER_API_KEY_HASH` | Pre-seeded app auth hash. Needed with Docker Compose ([#103](https://github.com/patchhive/tendwright/issues/103)). Without Docker you can generate the first key on the page. |
| `MERGE_KEEPER_SERVICE_TOKEN_HASH` | Service token record for HiveCore or other PatchHive product callers, written by `POST /auth/generate-service-token`. A plain SHA-256 hash also works, but its token can only read runs, not start checks ([#265](https://github.com/patchhive/tendwright/issues/265)). |
| `MERGE_KEEPER_DB_PATH` | SQLite path for readiness history. |
| `MERGE_KEEPER_PORT` | Backend port for split local runs. |
| `RUST_LOG` | Rust logging level. |

Reading pull requests, reviews, and commit health is enough for the base product loop. On the page and in the API, publishing is a choice for each run. A run that GitHub's webhook starts publishes without asking when `MERGE_KEEPER_GITHUB_TOKEN_RW` is set. A successful PAT path requires both the commit-status fallback and the maintained PR comment; a native check run is available only when MergeKeeper uses a GitHub App token.

## Integrations

MergeKeeper is stronger when the rest of PatchHive is available, but it still works on its own.

- `PATCHHIVE_REVIEW_BEE_URL` adds review churn context.
- `PATCHHIVE_TRUST_GATE_URL` adds safety and policy pressure.
- `PATCHHIVE_REPO_MEMORY_URL` adds repo-specific merge expectations.

If those services are not configured, MergeKeeper falls back to GitHub-only readiness logic. A ReviewBee, TrustGate or RepoMemory that is configured but does not answer holds the pull request.

## Safety Boundary

MergeKeeper is merge-readiness-first. It does not merge code, bypass review, approve pull requests, or force checks green in the MVP. Its job is to make the path to merge obvious and explainable.

## HiveCore Fit

HiveCore shows MergeKeeper's checks on the home page and can start one. MergeKeeper keeps owning its GitHub reads and readiness decision.

## Standalone Repository

The PatchHive monorepo is the source of truth for MergeKeeper development. The standalone [`patchhive/mergekeeper`](https://github.com/patchhive/mergekeeper) repository is an exported mirror of this directory.

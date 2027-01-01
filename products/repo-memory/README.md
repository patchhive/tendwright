# RepoMemory by PatchHive

RepoMemory turns merged history and review pain into durable repo memory. It captures what a
repository has already learned from merged pull requests, reviewer feedback, recurring bug
themes, and repeated hotspots so humans and agents do not keep rediscovering the same
architectural expectations over and over.

## Documentation

- Full product doc: [docs/products/repo-memory.md](../../docs/products/repo-memory.md)
- FailGuard capability doc: [docs/products/failguard.md](../../docs/products/failguard.md)
- Product docs index: [docs/products/README.md](../../docs/products/README.md)

> This README is the getting-started entry point. The full product doc carries the API
> reference, technical architecture, complete configuration reference, monitoring, deployment,
> and troubleshooting.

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

- ingest merged pull requests, review feedback, issues, and file hotspots
- extract memory entries with evidence and confidence
- build reviewer and maintainer profile memories from repeated patterns
- store curated memories as signals, policies, or suppressed items
- queue, review, dismiss, and promote FailGuard lessons from bugs, outages, rejected patches, and painful reviews
- expose prompt-pack and context endpoints for other PatchHive products
- compare each ingest to the previous one so memory drift is visible over time

## Cross-Product Use

RepoMemory is already useful on its own, but it also acts as infrastructure for the rest of PatchHive.

- RepoReaper can use it before patch generation.
- TrustGate can use it before diff review.
- MergeKeeper can use it for repo-specific merge expectations.
- ReleaseSentry can use it before it judges a release.
- FailGuard uses it to turn reviewed bad outcomes into pinned failure-pattern policy memories.

When enabled, downstream products can call RepoMemory through `PATCHHIVE_REPO_MEMORY_URL`.
In Tendwright they are connected without any setting.

## FailGuard Lessons

RepoMemory owns the FailGuard review loop:

- `GET /failguard/candidates` lists suggested lessons by repo and status.
- `POST /failguard/candidates` queues a bad outcome from an operator, TrustGate, RepoReaper, HiveCore, or another product.
- `POST /failguard/candidates/:id/interpret` retries the bounded review-only AI interpretation.
- `POST /failguard/candidates/:id/promote` turns a reviewed candidate into a curated `failure_pattern` memory.
- `POST /failguard/candidates/:id/dismiss` rejects noisy or unhelpful candidates, which then stay dismissed. `/reopen` undoes it.
- `POST /failguard/guardrails/:id/retire` stops a promoted lesson, and `/restore` brings it back.
- `POST /failguard/simulate` shows which changes TrustGate already reviewed a lesson
  would have applied to, before it is promoted.
- `GET /failguard/outcomes` lists what became of each change a lesson matched, and
  `POST /failguard/outcomes/:id` records a person's decision.
- `POST /failguard/lessons` still captures an already-approved lesson directly.

Promoted lessons carry path evidence, a prevention rule, and policy/pinned curation by default.
TrustGate already consumes these memories through the RepoMemory context endpoint, so approved
FailGuard lessons can become future warnings or blocks without making FailGuard a separate product.

TrustGate submits candidates automatically when it returns `warn` or `block`. RepoReaper
submits candidates automatically when Smith rejects a generated patch below the configured
confidence threshold. HiveCore submits one when a PatchHive pull request is closed without a
merge. All three integrations are best-effort and are skipped when RepoMemory is not connected.

## Quick Start

### Docker

```bash
[ -e .env ] || cp .env.example .env
../../scripts/set-suite-api-key.sh --products repo-memory --no-suite   # asks for the key you sign in with
mkdir -p data && sudo chown 10001:10001 data   # the container runs as this user
docker compose up --build
```

[Running one product alone](../../docs/products/README.md#running-one-product-alone) explains the
extra steps, and how to set the key outside this repository.

Frontend: `http://localhost:5176`
Backend: `http://localhost:8030`

### Split Backend and Frontend

```bash
# Terminal 1
cd backend
[ -e .env ] || cp ../.env.example .env
cargo run

# Terminal 2
cd frontend
npm install
VITE_API_URL=http://127.0.0.1:8030 npm run dev
```

Generate the first local API key from the UI at `http://localhost:5176`. The
frontend uses `@patchhivehq/ui` and `@patchhivehq/product-shell`. The
generated prompt pack is meant to be reused as context, not treated as
infallible policy.

### Frontend

RepoMemory is mounted in-process by the unified backend. Its frontend lives in
`frontend/` and has GitHub history ingest,
filterable memory evidence, curation, consumer context preview, run diffs,
prompt-pack copy, saved views, and the complete FailGuard
suggest/review/promote/dismiss loop.

## Configuration

| Variable | Purpose |
| --- | --- |
| `PATCHHIVE_GITHUB_TOKEN_RO` | Suite-wide classic PAT for GitHub reads. Use `public_repo` for public repositories or `repo` for private repositories. |
| `REPO_MEMORY_API_KEY_HASH` | SHA-256 hash, in hex, of the API key. Required with Docker Compose. Without Docker you can generate the first key on the page. |
| `REPO_MEMORY_SERVICE_TOKEN_HASH` | Service token record, written by `POST /auth/generate-service-token`. A plain SHA-256 hash also works, but such a token can only read `/runs` ([#265](https://github.com/patchhive/tendwright/issues/265)). |
| `REPO_MEMORY_DB_PATH` | SQLite path for runs and memory entries. |
| `REPO_MEMORY_PORT` | Backend port for split local runs. |
| `PATCHHIVE_AI_URL` | Optional OpenAI-compatible gateway used for FailGuard interpretation after raw evidence is saved. |
| `PATCHHIVE_AI_GATEWAY_API_KEY` | Scoped bearer credential required for a loopback PatchHive AI gateway. |
| `REPO_MEMORY_FAILGUARD_AI_ENABLED` | Enable review-only AI interpretation (`true`). |
| `REPO_MEMORY_FAILGUARD_AI_MODEL` | Interpretation model (`gpt-5.4-mini`). |
| `REPO_MEMORY_FAILGUARD_AI_TIMEOUT_SECS` | Per-call timeout, clamped to 5–30 seconds (`30`). |
| `REPO_MEMORY_FAILGUARD_AI_MAX_CALLS_PER_HOUR` | Durable admission limit, clamped to 1–200 (`20`). |
| `RUST_LOG` | Rust logging level. |

RepoMemory works best with a classic GitHub token. Reading merged pull requests, reviews,
and issues is enough for the core MVP loop.

## Safety Boundary

RepoMemory is intentionally context-first. It does not open pull requests, mutate repositories,
or automatically promote every bad outcome into durable policy. FailGuard is a cross-cutting
capability surfaced through RepoMemory, not a standalone product; humans can review, promote, or
dismiss candidates before they become pinned failure-pattern memories. AI output is stored
separately from source evidence and can prefill the review form, but it cannot promote, dismiss,
dispatch, publish, or widen a candidate's scope.

## HiveCore Fit

HiveCore shows RepoMemory's health, capabilities, and run history. It does not show context
availability or FailGuard review pressure. Other products consume RepoMemory through its own API.

## Standalone Repository

The PatchHive monorepo is the source of truth for RepoMemory development. The standalone
[`patchhive/repomemory`](https://github.com/patchhive/repomemory) repository is an exported mirror
of this directory.

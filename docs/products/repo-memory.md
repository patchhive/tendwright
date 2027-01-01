# RepoMemory

<p align="center">
  <img src="../assets/patchhive3.png" width="120" alt="PatchHive logo" />
</p>

RepoMemory turns merged history, review feedback, recurring failures, and file hotspots into durable repository knowledge that humans and PatchHive products can reuse.

## Product Role

RepoMemory is the durable context layer in PatchHive. It captures what a repository has already learned from merged pull requests, reviewer feedback, recurring bug themes, and repeated hotspots — so humans and agents do not keep rediscovering the same architectural expectations over and over.

It acts as infrastructure for the rest of PatchHive:

- **RepoReaper** can query context before patch generation.
- **TrustGate** can query context before diff review.
- **MergeKeeper** can use repo-specific merge expectations.
- **ReleaseSentry** can query context before it judges a release.
- **FailGuard** uses RepoMemory to turn reviewed bad outcomes into pinned failure-pattern policy memories (FailGuard lives in this product — see [failguard.md](./failguard.md)).

When enabled, downstream products call RepoMemory through `PATCHHIVE_REPO_MEMORY_URL`. In Tendwright they are connected without any setting.

## Core Workflow

1. **Ingest** merged pull requests, review feedback, closed issues, and file hotspots from GitHub.
2. **Extract** memory entries with evidence, confidence, frequency, and tags using deterministic heuristics (no AI provider required for the MVP loop).
3. **Categorize** memories by kind: `review_rule`, `testing_expectation`, `hotspot`, `failure_pattern`, `reviewer_profile`, `maintainer_profile`.
4. **Store** curated memories with disposition (`signal`, `policy`, or `suppressed`) and pinned status.
5. **Build** a prompt pack (markdown) that aggregates all memories into reusable context.
6. **Compare** each ingest to the previous one so memory drift is visible over time.
7. **Queue** FailGuard candidates from operators, TrustGate warnings/blocks, RepoReaper rejections, and PatchHive pull requests that were closed without a merge (from HiveCore).
8. **Review, promote, or dismiss** FailGuard candidates; promoted candidates become curated `failure_pattern` memories.

## Inputs

- **GitHub token** (optional, via `PATCHHIVE_GITHUB_TOKEN_RO`): suite-wide classic PAT with `public_repo` for public repositories or `repo` for private repositories.
- **Repository reference** (`owner/repo` format): target repo for ingestion. Capitals do not matter: names are saved and returned in lowercase.
- **Ingest parameters**: merged PR limit (5–40), issue limit (5–40), lookback window (30–730 days).
- **FailGuard candidates** from operators, TrustGate (`warn`/`block`), RepoReaper (Smith rejection below confidence threshold), HiveCore (a PatchHive pull request closed without a merge), or future products.

## Outputs

- **Memory entries**: structured records with kind, title, detail, confidence (0–96), frequency, disposition, evidence URLs, and tags.
- **Prompt pack**: markdown document with sections for operator policies, conventions, failure patterns, hotspots, reviewer signatures, and maintainer patterns.
- **Context response**: ranked, consumer-aware subset of memories filtered by changed paths and task/diff summary tokens.
- **FailGuard lesson**: a durable `failure_pattern` memory with policy disposition and pinned status.
- **Run diff**: comparison between consecutive ingests showing new, strengthened, faded, and retired entries.
- **Overview and history**: aggregate counts, known repos, featured memories, and run history for UI display.

## Safety Boundary

RepoMemory is intentionally context-first. It does **not** open pull requests, mutate repositories, or automatically promote every bad outcome into durable policy. FailGuard is a cross-cutting capability surfaced through RepoMemory, not a standalone product — humans review, promote, or dismiss candidates before they become pinned failure-pattern memories.

## Local Development

### Docker (recommended)

```bash
cd products/repo-memory
[ -e .env ] || cp .env.example .env
../../scripts/set-suite-api-key.sh --products repo-memory --no-suite   # asks for the key you sign in with
mkdir -p data && sudo chown 10001:10001 data   # the container runs as this user
docker compose up --build
```

[Running one product alone](README.md#running-one-product-alone) explains the extra steps.

Defaults:
- Frontend: `http://localhost:5176`
- Backend: `http://localhost:8030`

### Split Backend and Frontend

```bash
# Terminal 1
cd products/repo-memory/backend
[ -e .env ] || cp ../.env.example .env
cargo run

# Terminal 2
cd products/repo-memory/frontend
npm install
VITE_API_URL=http://127.0.0.1:8030 npm run dev
```

Generate the first local API key from the UI at `http://localhost:5176`.

### Frontend

RepoMemory is mounted directly by `patchhive-backend` at
`/api/products/repo-memory`. Its frontend lives in
`frontend/`. It has ingest, memory search and curation, consumer context
preview, history and run diffs, prompt-pack handoff, FailGuard review and
promotion, diagnostics, saved views, progressive lists, and suite-wide
light/dark persistence.

## Configuration

| Variable | Purpose | Default |
|---|---|---|
| `PATCHHIVE_GITHUB_TOKEN_RO` | Suite-wide classic PAT for GitHub reads. Use `public_repo` for public repositories or `repo` for private repositories. | unset |
| `REPO_MEMORY_API_KEY_HASH` | SHA-256 hash, in hex, of the API key. Required with Docker Compose. Without Docker you can generate the first key on the page. | unset |
| `REPO_MEMORY_SERVICE_TOKEN_HASH` | Service token record, written by `POST /auth/generate-service-token`. A plain SHA-256 hash also works, but such a token can only read `/runs` ([#265](https://github.com/patchhive/tendwright/issues/265)). | unset |
| `REPO_MEMORY_DB_PATH` | SQLite path for runs and memory entries. `PATCHHIVE_DB_PATH`, when set, wins over it. | `repo-memory.db` |
| `REPO_MEMORY_DB_POOL_SIZE` | SQLite connection pool size. | `PATCHHIVE_DB_POOL_SIZE`, or `4` |
| `REPO_MEMORY_PORT` | Backend port for split local runs. | `8030` |
| `PATCHHIVE_AI_URL` | Optional OpenAI-compatible gateway for FailGuard semantic interpretation. | unset |
| `PATCHHIVE_AI_GATEWAY_API_KEY` | Scoped credential for the loopback PatchHive AI gateway. | unset |
| `PATCHHIVE_AI_API_KEY` | Credential for a gateway on another machine, when no gateway key is set. | unset |
| `REPO_MEMORY_FAILGUARD_AI_ENABLED` | Enable review-only FailGuard interpretation. | `true` |
| `REPO_MEMORY_FAILGUARD_AI_MODEL` | Interpretation model. | `gpt-5.4-mini` |
| `REPO_MEMORY_FAILGUARD_AI_TIMEOUT_SECS` | Per-call timeout, clamped to 5–30 seconds. | `30` |
| `REPO_MEMORY_FAILGUARD_AI_MAX_CALLS_PER_HOUR` | Durable hourly admission ceiling, clamped to 1–200. | `20` |
| `PATCHHIVE_TRUST_GATE_URL` / `PATCHHIVE_TRUST_GATE_SERVICE_TOKEN` | TrustGate, whose saved reviews the lesson simulation uses. Not needed in Tendwright. | unset |
| `RUST_LOG` | Rust logging level. | `info` |

Tendwright-wide settings are in [CONFIGURATION_STANDARDS.md](../CONFIGURATION_STANDARDS.md).

## Technical Architecture

### Module Tree

```
lib.rs                           Router, auth middleware, startup, shared runtime entry
main.rs                          Standalone listener and CORS wrapper
├── auth                         (from patchhive_product_core) API-key + service-token auth
├── db.rs                        SQLite persistence (runs, entries, curations, FailGuard candidates)
│   ├── candidates.rs            FailGuard candidates
│   ├── guardrails.rs            Guardrails
│   ├── outcomes.rs              What became of matched changes
│   └── repo_names.rs            Lowercase repository names
├── github.rs                    GitHub data fetching (merged PRs, reviews, comments, files, closed issues)
├── models.rs                    All request/response types, stable memory refs
├── startup.rs                   Config validation checks (auth, GitHub token, DB)
├── state.rs                     AppState — reqwest Client with 10s connect / 30s timeout
└── pipeline.rs                  Module hub, type aliases, structs (PullBundle, SignalBucket), tests
    ├── routes.rs                All route handlers (auth, health, overview, memories, context, history, ingest, FailGuard)
    ├── memory_run.rs            Build memory run from GitHub data — extract memories, classify feedback, build summary + prompt pack
    ├── failguard.rs             FailGuard route handlers — capture lesson, list/promote/dismiss/reopen candidates
    ├── failguard_ai.rs          AI interpretation of a candidate
    ├── candidate_intake.rs      Create candidates, and count each failure once
    ├── guardrail_lifecycle.rs   Retire and restore guardrails
    ├── lesson_guards.rs         The regression test that guards a lesson
    ├── guardrail_scope.rs       Decide which changes a guardrail applies to
    ├── outcomes.rs              What became of matched changes
    ├── simulation.rs            Try a lesson on changes TrustGate already reviewed
    ├── context.rs               Context ranking — score entries by path match, token match, kind bonus, curation bonus
    ├── diff.rs                  Build run diffs — compare consecutive ingests by memory_ref
    ├── helpers.rs               Shared helpers — build_entry, build_summary, build_prompt_pack, confidence scoring
    └── utils.rs                 Shared utilities — normalization, error constructors, path bucketing, tokenization, stopwords
```

### Key Dependencies

- **axum** — HTTP framework (router, middleware, extractors)
- **rusqlite** — SQLite driver (via `patchhive_product_core::sqlite` pooled connections)
- **reqwest** — HTTP client for GitHub API
- **patchhive_github_data** — shared GitHub data fetching models and client
- **patchhive_product_core** — shared auth, CORS, rate limiting, startup checks, SQLite pool
- **serde / serde_json** — serialization
- **chrono** — timestamps and date filtering
- **uuid** — run and candidate IDs
- **once_cell** — the database pool

### Data Flow

```
 POST /ingest
     │
     ├─ fetch_merged_pull_requests(repo, limit, since_days)
     ├─ for each PR → fetch_pr_reviews, fetch_pr_review_comments, fetch_pr_files
     ├─ fetch_closed_issues(repo, limit, since_days)
     │
     └─ build_memory_run(params, bundles, issues, partial_read_warnings)
            │
            ├─ Collect review feedback → classify into buckets (tests, helpers, validation, naming, docs, errors)
            ├─ Build reviewer profiles by author (category counts, path counts)
            ├─ Build maintainer profiles by author (merged PRs, source/tests ratios)
            ├─ Detect hotspots (dir counts, file review churn)
            ├─ Detect failure patterns (bug-like issue tokenization)
            ├─ Detect testing expectations (merged PRs with source + test changes)
            ├─ Compute confidence = 42 + (frequency × 9.5) + (evidence_count.min(4) × 4.0)
            ├─ build_summary(entries, counts)
            └─ build_prompt_pack(repo, summary, entries) → markdown
            │
            └─ db::save_run(run) → SQLite (memory_runs + memory_entries)

 POST /context
     │
     ├─ db::list_history(repo) → latest run, or 404
     ├─ db::list_memories(repo) → active memories (latest ingest plus older pinned policies)
     ├─ drop lessons that do not apply to this change
     ├─ record the change for FailGuard's outcomes, and match guardrails
     └─ rank_context_entries(entries, consumer, changed_paths, task_summary, diff_summary, limit)
            │
            ├─ Tokenize changed_paths and context terms
            ├─ Score each entry: confidence × 0.48 + frequency × 6 + path_matches × 18 + term_matches × 7
            ├─ Apply kind bonus per consumer (trust-gate, repo-reaper, generic)
            ├─ Apply profile path bonus for reviewer/maintainer profiles
            ├─ Apply curation bonus (pinned = +24, policy = +18)
            ├─ Sort by: pinned > disposition > retrieval_score > frequency
            ├─ Drop suppressed entries
            ├─ Drop entries without a match, unless pinned, policy, score ≥ 68, or no context was given
            └─ Take top N

 FailGuard Flow
     │
     ├─ POST /failguard/candidates → persist raw candidate → bounded typed AI interpretation → status="open"
     ├─ GET  /failguard/candidates → db::list_failguard_candidates(repo, status)
     ├─ POST /failguard/candidates/:id/interpret → retry review-only interpretation
     ├─ POST /failguard/candidates/:id/promote → candidate_to_lesson_request → save_failguard_lesson → status="promoted"
     │       └─ save_failguard_lesson: carry forward latest entries + new failure_pattern → save_run + save_memory_curation
     └─ POST /failguard/candidates/:id/dismiss → db::update_failguard_candidate_status → status="dismissed"
```

### FailGuard

FailGuard lives in RepoMemory. It provides a review loop for bad outcomes before they become durable failure-pattern memories:

- **Sources**: operators (manual), TrustGate (`warn`/`block` -> `trustgate-warn`/`trustgate-block`), RepoReaper (Smith rejection -> `repo-reaper-rejection`), HiveCore (a PatchHive pull request closed without a merge -> `hivecore-pr-outcome`, with no paths). Only people report `reverted-pr` and `reviewbee-thread`; no product sends them.
- **Confidence defaults**: `trustgate-block` = 86, `trustgate-warn` = 78, `repo-reaper-rejection` = 82, `reverted-pr` = 88, `reviewbee-thread` = 74, `operator` = 70.
- **Confidence is a weight, not a measured chance.** It puts lessons and candidates in order. A report keeps the number that its sender gave, or else starts with the one above for its kind. TrustGate sends 90 for a block and 78 for a warning, RepoReaper sends 100 minus Smith's confidence (kept between 55 and 92), and HiveCore sends 90. A lesson that a person promotes gets a fixed 94 as a rule or 82 otherwise, however often it was seen. Only what RepoMemory extracts itself uses the formula with frequency and evidence. The page says which of these applies to each lesson.
- **Statuses**: `open` (awaiting review), `promoted` (accepted → memory), `dismissed` (rejected).
- **Integration**: TrustGate submits candidates automatically on `warn` or `block`, unless the only findings are a guardrail match or a RepoMemory that did not answer. RepoReaper submits candidates when Smith rejects below configured confidence threshold. HiveCore submits one when a PatchHive pull request is closed without a merge. All three are best-effort and skipped when RepoMemory is not connected.
- **Interpretation**: Raw candidates are durable before optional AI work. The tagged interpretation preserves observed, failed, not-observed, and unknown states; only an operator can promote it.

## API Endpoints

The routes are defined in `backend/src/lib.rs`. Routes marked **public** do not require authentication; all others require `X-API-Key`. A service token (`X-PatchHive-Service-Token`) works for `GET /runs`, `GET /runs/:id`, `/ingest`, `/context`, `/failguard/candidates` (`POST`), `/failguard/candidates/:id/interpret`, `/failguard/simulate`, `/failguard/changes/result` and `/failguard/changes/checks`. Only an operator can decide about lessons and memories: promote, dismiss, reopen, retire, restore, capture a lesson, or change a memory.

### Auth & Startup (public)

| Method | Path | Handler | Description |
|---|---|---|---|
| GET | `/health` | `pipeline::health` | Health check — returns status, version, auth state, DB health, GitHub readiness, counts |
| GET | `/startup/checks` | `pipeline::startup_checks_route` | Startup validation checks |
| GET | `/capabilities` | `pipeline::capabilities` | Advertised product capabilities and links |
| GET | `/auth/status` | `pipeline::auth_status` | Auth configuration status |
| POST | `/auth/login` | `pipeline::login` | Validate API key (returns 503 if auth not enabled, 401 on bad key) |
| POST | `/auth/generate-key` | `pipeline::gen_key` | Generate first API key (localhost-only, fails if auth already configured) |
| POST | `/auth/generate-service-token` | `pipeline::gen_service_token` | Generate service token for HiveCore (needs `X-API-Key`, or localhost while there is no key; 403 if already configured) |
| POST | `/auth/rotate-service-token` | `pipeline::rotate_service_token` | Rotate existing service token (same access; 409 if there is none yet) |

### Overview & Discovery (protected)

| Method | Path | Handler | Description |
|---|---|---|---|
| GET | `/overview` | `pipeline::overview` | Product overview — counts, known repos, featured memories (top 8) |
| GET | `/repos` | `pipeline::known_repos` | List known repos with last ingested time, run count, memory count, top memory |
| GET | `/runs` | `pipeline::runs` | Run history in contract format (for HiveCore) |

### Memories (protected)

| Method | Path | Handler | Description |
|---|---|---|---|
| GET | `/memories` | `pipeline::memories` | List memories — optional query params: `repo`, `kind`, `search`, `run_id`. Without `run_id`, returns the active set: the latest ingest plus older explicitly pinned policy memories. |
| POST | `/memories/curation` | `pipeline::curate_memory` | Set memory disposition (`signal`/`policy`/`suppressed`) and pinned status. Body: `MemoryCurationUpdate { repo, memory_ref, disposition, pinned }`. |

**Request shape** (`POST /memories/curation`):
```json
{
  "repo": "owner/repo",
  "memory_ref": "owner-repo__review-rule__reviewers-repeatedly-ask-for-tests",
  "disposition": "policy",
  "pinned": true
}
```

### Ingestion (protected, service-dispatch)

| Method | Path | Handler | Description |
|---|---|---|---|
| POST | `/ingest` | `pipeline::ingest` | Ingest repo history from GitHub. Body: `IngestParams { repo, merged_pr_limit, issue_limit, since_days }`. Returns `IngestRecord`. Answers 403 for a repository that is excluded or opted out. |

**Request shape** (`POST /ingest`):
```json
{
  "repo": "owner/repo",
  "merged_pr_limit": 18,
  "issue_limit": 24,
  "since_days": 180
}
```

**Response shape** (`IngestRecord`):
```json
{
  "id": "uuid",
  "repo": "owner/repo",
  "created_at": "2026-06-28T00:00:00Z",
  "params": { ... },
  "summary": {
    "merged_prs_analyzed": 18,
    "review_feedback_items": 42,
    "closed_issues_analyzed": 12,
    "partial_read_warnings": 0,
    "memories_created": 15,
    "conventions": 3,
    "failures": 2,
    "hotspots": 4,
    "top_memory": "Reviewers repeatedly ask for tests"
  },
  "prompt_pack": "# RepoMemory Prompt Pack\n...",
  "entries": [ ... ]
}
```

**Error codes**:
- `400 BAD_REQUEST` — invalid repo format (not `owner/repo`). Numbers out of range are moved to the nearest allowed value.
- `403 FORBIDDEN` — the repository is excluded or opted out
- `502 BAD_GATEWAY` — upstream GitHub API failure
- `500 INTERNAL_SERVER_ERROR` — DB or processing error

### Context (protected, service-dispatch)

| Method | Path | Handler | Description |
|---|---|---|---|
| POST | `/context` | `pipeline::context` | Retrieve ranked repo context for a consumer (e.g., `trust-gate`, `repo-reaper`). Body: `ContextRequest { repo, consumer, changed_paths, task_summary, diff_summary, limit, change }`. Returns `ContextResponse`. |

**Request shape** (`POST /context`):
```json
{
  "repo": "owner/repo",
  "consumer": "trust-gate",
  "changed_paths": ["src/auth.rs"],
  "task_summary": "Add webhook signing",
  "diff_summary": "+50 -10 lines",
  "limit": 6
}
```

The optional `change` (`{ change_ref, revision, title }`) names the change, so that FailGuard can record what becomes of it.

**Response shape** (`ContextResponse`):
```json
{
  "repo": "owner/repo",
  "consumer": "trust-gate",
  "run_id": "uuid",
  "created_at": "2026-06-28T00:00:00Z",
  "summary": "RepoMemory selected 3 relevant active memories for owner/repo, including 1 policy memory, with 1 pinned.",
  "prompt_lines": ["Add or update tests when touching auth behavior.", "..."],
  "entries": [{
    "id": "...",
    "memory_ref": "...",
    "kind": "testing_expectation",
    "title": "Tests are expected for auth changes",
    "detail": "...",
    "prompt_line": "...",
    "confidence": 82.0,
    "frequency": 4,
    "retrieval_score": 94.5,
    "disposition": "policy",
    "pinned": true,
    "matched_paths": ["src/auth.rs"],
    "matched_terms": ["signing", "auth"],
    "tags": ["tests", "merged-pr-pattern"],
    "evidence": [ ... ]
  }],
  "guardrails": [ ... ]
}
```

**Error codes**:
- `400 BAD_REQUEST` — invalid repo format
- `404 NOT_FOUND` — no ingested history for repo

### History (protected)

| Method | Path | Handler | Description |
|---|---|---|---|
| GET | `/history` | `pipeline::history` | List all runs, optionally filtered by `?repo=owner/repo`. Returns `{ history: [HistoryItem, ...] }`. |
| GET | `/history/:id` | `pipeline::history_detail` | Get full run details including entries. Also aliased as `GET /runs/:id`. Returns `IngestRecord`. |
| GET | `/history/:id/diff` | `pipeline::history_diff` | Compare run with previous run. Returns `RunDiffResponse`. |
| GET | `/history/:id/prompt-pack` | `pipeline::prompt_pack` | Get the prompt pack for a specific run. Returns `{ id, repo, prompt_pack }`. |

**`RunDiffResponse` shape**:
```json
{
  "repo": "owner/repo",
  "run_id": "uuid",
  "previous_run_id": "uuid",
  "created_at": "2026-06-28T00:00:00Z",
  "previous_created_at": "2026-06-21T00:00:00Z",
  "summary": "Compared with the previous RepoMemory run, owner/repo has 2 new, 1 strengthened, 0 faded, and 1 retired memories.",
  "counts": {
    "new_entries": 2,
    "strengthened_entries": 1,
    "faded_entries": 0,
    "retired_entries": 1
  },
  "new_entries": [ ... ],
  "strengthened_entries": [ ... ],
  "faded_entries": [ ... ],
  "retired_entries": [ ... ]
}
```

Each list holds at most 8 entries. `counts` has the full numbers.

**Error codes**:
- `404 NOT_FOUND` — run ID not found

### FailGuard (protected)

| Method | Path | Handler | Description |
|---|---|---|---|
| GET | `/failguard/candidates` | `pipeline::failguard_candidates` | List FailGuard candidates — optional query params: `?repo=owner/repo&status=open` (default: `open`). Returns `{ candidates: [FailGuardCandidate, ...] }`. |
| POST | `/failguard/candidates` | `pipeline::create_failguard_candidate` | Queue a bad outcome for review. Body: `FailGuardCandidateRequest`. Returns `{ ok, message, candidate }`. |
| POST | `/failguard/candidates/:id/promote` | `pipeline::promote_failguard_candidate` | Promote candidate → curated `failure_pattern` memory. Body: `FailGuardCandidatePromoteRequest`. Returns `{ ok, message, candidate, run, entry, guardrail }`. |
| POST | `/failguard/candidates/:id/dismiss` | `pipeline::dismiss_failguard_candidate` | Dismiss candidate. Body: `FailGuardCandidateDismissRequest { reason }`. Returns `{ ok, message, candidate }`. |
| POST | `/failguard/candidates/:id/reopen` | `pipeline::reopen_failguard_candidate` | Put a dismissed candidate back in the review queue. Returns `{ ok, message, candidate }`. |
| POST | `/failguard/candidates/:id/interpret` | `pipeline::retry_failguard_interpretation` | Retry the AI interpretation of an open candidate. Returns `{ ok, message, candidate }`. |
| GET | `/failguard/guardrails` | `pipeline::failguard_guardrails` | List guardrails. Optional `repo`, `status` (default: `active`). Returns `{ guardrails: [...] }`. |
| GET | `/failguard/matches` | `pipeline::failguard_matches` | List changes that matched a guardrail. Optional `repo`, `consumer`, `limit`. Returns `{ matches: [...] }`. |
| POST | `/failguard/guardrails/:id/retire` | `pipeline::retire_failguard_guardrail` | Retire a guardrail and suppress its memory. Returns `{ ok, message, guardrail }`. |
| POST | `/failguard/guardrails/:id/guard` | `pipeline::set_guardrail_guard` | Set or remove the test that guards a lesson. Body: `{ guard: { path, text, check } }` or `{ guard: null }`. API key only. |
| POST | `/failguard/guardrails/:id/restore` | `pipeline::restore_failguard_guardrail` | Make a retired guardrail and its memory active again. Returns `{ ok, message, guardrail }`. |
| GET | `/failguard/outcomes` | `pipeline::failguard_outcomes` | List what became of matched changes, with counts by state. Optional `repo`, `guardrail_id`, `limit`. |
| POST | `/failguard/outcomes/:id` | `pipeline::decide_failguard_outcome` | Record a person's decision. Body: `state`, `note`. API key only. |
| POST | `/failguard/changes/result` | `pipeline::report_change_result` | Record a pull request's result. Body: `repo`, `change_ref`, `result`. |
| POST | `/failguard/changes/checks` | `pipeline::report_guard_results` | Record what a commit did to the lessons' tests. Body: `repo`, `change`, `results`. |
| POST | `/failguard/simulate` | `pipeline::simulate_failguard_lesson` | Show which changes TrustGate reviewed a lesson would have applied to. Body: `repo`, `candidate_id` (optional), `affected_paths`, `disposition`, `pinned`, `guard` (optional). Saves nothing. |
| POST | `/failguard/lessons` | `pipeline::capture_failguard_lesson` | Capture an already-approved FailGuard lesson directly (skips candidate queue). Body: `FailGuardLessonRequest`. Returns `{ ok, message, run, entry, guardrail }`. |

**`FailGuardCandidateRequest` shape**:
```json
{
  "repo": "owner/repo",
  "source_type": "trustgate-block",
  "source_ref": "review-42",
  "incident_ref": "",
  "title": "Diff touched auth without tests",
  "outcome": "TrustGate blocked a generated patch because auth behavior changed without coverage.",
  "lesson": "",
  "prevention": "",
  "affected_paths": ["src/auth.rs"],
  "evidence": ["TrustGate block #42"],
  "confidence": null
}
```

Reports with the same `incident_ref` are counted as one failure. It defaults to `source_ref`.

**`FailGuardCandidatePromoteRequest` shape**:
```json
{
  "title": "Auth changes must include test coverage",
  "outcome": null,
  "lesson": null,
  "prevention": "Block patches that touch auth code without test additions.",
  "affected_paths": null,
  "evidence": null,
  "disposition": "policy",
  "pinned": true,
  "whole_repo": false,
  "guard": null
}
```

**Error codes**:
- `400 BAD_REQUEST` — invalid repo format, missing required fields, non-open candidate, empty title/outcome/lesson/prevention, no `affected_paths` without `"whole_repo": true`
- `404 NOT_FOUND` — candidate, guardrail, or outcome ID not found
- `409 CONFLICT` — a `missed` outcome can't be decided

### FailGuardCandidate Fields

| Field | Type | Description |
|---|---|---|
| `id` | string | UUID |
| `repo` | string | `owner/repo` |
| `source_type` | string | Normalized: `operator`, `trustgate-block`, `trustgate-warn`, `repo-reaper-rejection`, `reverted-pr`, `reviewbee-thread`, etc. |
| `source_ref` | string | Reference to the original event (review ID, run ID, etc.) |
| `title` | string | Short title (max 140 chars) |
| `outcome` | string | Bad outcome description (max 320 chars) |
| `lesson` | string | Durable lesson (max 260 chars, auto-drafted if empty) |
| `prevention` | string | Prevention rule (max 260 chars, auto-drafted if empty) |
| `affected_paths` | string[] | File paths (max 12) |
| `evidence` | string[] | Evidence URLs or notes (max 10) |
| `confidence` | number | 10.0–96.0, default depends on source_type |
| `correlation_key` | string | Reports that share it are one failure |
| `occurrence_count` | number | How often it was reported |
| `status` | string | `open`, `promoted`, `dismissed` |
| `memory_ref` | string | Stable ref if promoted |
| `resolution_note` | string | Note from promotion/dismissal |
| `recurrence_of` | string | The earlier candidate, if the failure came back after promotion |
| `created_at` | string | RFC 3339 |
| `updated_at` | string | RFC 3339, or `YYYY-MM-DD HH:MM:SS` in UTC after a promote, dismiss, or reopen |
| `last_seen_at` | string | Time of the newest report |
| `interpretation` | object | AI proposal. Its `status` is `observed`, `failed`, `not_observed`, or `unknown` |

## Monitoring

### Health Endpoint

`GET /health` returns:

```json
{
  "status": "ok",
  "version": "0.1.0",
  "product": "RepoMemory by PatchHive",
  "auth_enabled": true,
  "config_errors": 0,
  "db_ok": true,
  "db_path": "repo-memory.db",
  "counts": {
    "repos": 3,
    "runs": 12,
    "memories": 87
  },
  "github_ready": true,
  "github": {
    "token_configured": true,
    "token_verified": true
  },
  "memory_loop": "merged-prs + review feedback + closed issues"
}
```

- **`status`**: `"ok"` if no config errors and DB healthy; `"degraded"` otherwise.
- **`config_errors`**: count of error-level startup checks (from `startup::validate_config`).
- **`db_ok`**: true if the SQLite schema can be read.
- **`github_ready`**: true if GitHub accepted `PATCHHIVE_GITHUB_TOKEN_RO` at the last startup check. `github.token_configured` says if one is set.

### Logging

- Configurable via `RUST_LOG` environment variable (default: `info`).
- Uses `tracing` and `tracing-subscriber` with env-filter.

## Deployment

### Docker

```bash
cd products/repo-memory
[ -e .env ] || cp .env.example .env
# Edit .env with your configuration
../../scripts/set-suite-api-key.sh --products repo-memory --no-suite   # asks for the key you sign in with
mkdir -p data && sudo chown 10001:10001 data   # the container runs as this user
docker compose up --build
```

The `docker-compose.yml` (in `products/repo-memory/`) runs the Rust backend and frontend.

### Standalone Binary

```bash
cargo build --release -p repo-memory   # from the repository root
./target/release/repo-memory
```

## Troubleshooting

| Symptom | Cause | Check / Fix |
|---|---|---|
| `401 Unauthorized` on protected endpoints | Missing or invalid API key | Sign in with the key whose hash is in `REPO_MEMORY_API_KEY_HASH`. If it is lost, see the row on a hash mismatch below |
| `503 Service Unavailable` on `/auth/login` or any protected endpoint | Auth not configured yet | Generate the first API key on the page or with `POST /auth/generate-key`. With Docker, set `REPO_MEMORY_API_KEY_HASH` instead |
| Ingestion returns `502 Bad Gateway` | GitHub API error | Verify `PATCHHIVE_GITHUB_TOKEN_RO` is a valid classic PAT with `public_repo`, or `repo` for private repositories |
| Ingestion returns 0 memories | No merged PRs or closed issues in the lookback window | Increase `since_days` (max 730) or verify repo has recent PR/issue activity |
| `partial_read_warnings` > 0 in ingest summary | GitHub API rate limiting or permission errors on individual PR reviews/comments/files | Check GitHub token scopes and rate limit status |
| Health shows `status: "degraded"` | Config errors or DB connection failure | Check `config_errors` count and `db_ok` field; inspect startup checks via `GET /startup/checks` |
| `REPO_MEMORY_API_KEY_HASH` set but auth still fails | Hash mismatch | The stored hash belongs to another key. Put the SHA-256 hash of your key there and restart. Without Docker you can also remove the setting, restart, and generate a new key on the page |
| FailGuard candidate creation returns `400` | Missing required fields | Ensure `title`, `outcome`, and `repo` are non-empty; repo must be `owner/repo` format |
| FailGuard promotion returns `400` | Candidate is not in `open` status, or the lesson names no paths | Only open candidates can be promoted or dismissed. Add `affected_paths`, or set `"whole_repo": true` |

## Related Products

- **FailGuard**: FailGuard is a capability owned by RepoMemory. See [failguard.md](./failguard.md) for the detailed capability doc.
- **TrustGate**: Consumes RepoMemory context for diff review; submits FailGuard candidates on `warn`/`block`.
- **RepoReaper**: Consumes RepoMemory context before patch generation; submits FailGuard candidates on Smith rejection.
- **MergeKeeper**: Uses repo-specific merge expectations and FailGuard lessons, and reports what a commit did to a lesson's test.
- **ReleaseSentry**: Consumes RepoMemory context when it judges a release.
- **HiveCore**: Shows RepoMemory's health and run history; submits a FailGuard candidate when a PatchHive pull request is closed without a merge.

## Current Status

- **Version**: 0.1.0
- **Memory loop**: Merged PRs + review feedback + closed issues.
- **No AI provider required**: The MVP loop uses GitHub data plus deterministic extraction heuristics (classification of review sentences, tokenization of issue bodies, path bucketing, frequency counting, confidence scoring).
- **Auth**: API key for people, and a service token for HiveCore and other products. Without either, protected endpoints answer `503`.
- **Database**: SQLite via `patchhive_product_core::sqlite` pooled connections.
- **Frontend**: Uses `@patchhivehq/ui` and `@patchhivehq/product-shell`; the page lives in `frontend/`.

## Standalone Repository

The PatchHive monorepo is the source of truth for RepoMemory development. The standalone [`patchhive/repomemory`](https://github.com/patchhive/repomemory) repository is an exported mirror of this directory.

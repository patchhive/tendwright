# VulnTriage by PatchHive

VulnTriage turns vulnerability noise into a ranked engineering queue. It reads GitHub code scanning alerts and dependency alerts, then prioritizes those findings by severity, likely impact, owner hint, and next practical action so teams can stop treating every security finding like it deserves the same response.

## Documentation

- Full product doc: [docs/products/vuln-triage.md](../../docs/products/vuln-triage.md)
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

- read code scanning alerts and dependency alerts for a target repository
- group the findings into a practical triage queue
- rank each finding into action buckets such as `fix now`, `plan next`, or `watch`
- highlight likely ownership and the most useful next step
- save scan history so earlier snapshots can be reloaded and compared

## Quick Start

### Docker

```bash
[ -e .env ] || cp .env.example .env
../../scripts/set-suite-api-key.sh --products vuln-triage --no-suite   # asks for the key you sign in with
mkdir -p data && sudo chown 10001:10001 data   # the container runs as this user
docker compose up --build
```

[Running one product alone](../../docs/products/README.md#running-one-product-alone) explains the
extra steps, and how to set the key outside this repository.

Frontend: `http://localhost:5181`
Backend: `http://localhost:8110`
Suite backend route: `http://localhost:8100/api/products/vuln-triage`

### Split Backend and Frontend

```bash
# Terminal 1
cd backend
[ -e .env ] || cp ../.env.example .env
cargo run

# Terminal 2
cd frontend
npm install
VITE_API_URL=/api npm run dev
```

### Unified Backend Mode

VulnTriage's backend logic is exported as a product module and can run inside `services/patchhive-backend` without a separate product backend process:

```bash
# Terminal 1
PATCHHIVE_PRODUCTS=vuln-triage \
PATCHHIVE_BIND_ADDR=127.0.0.1:8100 \
cargo run --manifest-path services/patchhive-backend/Cargo.toml

# Terminal 2
npm --prefix products/vuln-triage/frontend install
npm --prefix products/vuln-triage/frontend run dev
```

The standalone backend is a thin launcher around the same product module.

> **UI:** The canonical specialist UI lives in `frontend/`, uses `@patchhivehq/ui`, and is the default Docker frontend.

## Configuration

| Variable | Purpose |
| --- | --- |
| `PATCHHIVE_GITHUB_TOKEN_RO` | Suite-wide classic PAT with `public_repo` or `repo` plus `security_events` for protected alert reads. |
| `VULN_TRIAGE_API_KEY_HASH` | Optional pre-seeded app auth hash. Otherwise generate the first local key from the UI. |
| `VULN_TRIAGE_SERVICE_TOKEN_HASH` | Optional pre-seeded service-token hash for HiveCore or other PatchHive product callers. |
| `VULN_TRIAGE_DB_PATH` | SQLite path for vulnerability triage history. |
| `VULN_TRIAGE_PORT` | Backend port for split local runs. |
| `RUST_LOG` | Rust logging level. |

VulnTriage works best with a classic GitHub token that has the matching security read permissions for the repositories being scanned. If `VULN_TRIAGE_API_KEY_HASH` is not set, generate the first local key from the UI (or `POST /auth/generate-key` from localhost). `VULN_TRIAGE_SERVICE_TOKEN_HASH` is the bootstrap credential used by HiveCore for inter-product calls via the `/scan/github/findings` dispatch path.

## Security Feed Access Boundary

VulnTriage's current MVP reads GitHub code scanning alerts and Dependabot security alerts. Those are protected repository feeds, not general public data. A valid token can still receive `403 Forbidden` on public repositories when the operator does not have security-read access or when the target repo has alerts disabled.

That means the current product is strongest for repos the operator owns, administers, or has been granted security access to. For outbound/random public repository discovery, VulnTriage needs a future public-intelligence fallback mode: OSV/GHSA advisory lookup, manifest and lockfile parsing, public dependency inference, and code-pattern heuristics. That fallback is a planned feature, not a current MVP bug.

## Safety Boundary

VulnTriage is intentionally read-only. It does not dismiss alerts, patch repositories, open issues, or publish security statuses. It uses `patchhive-github-security` for typed GitHub security reads and keeps ranking decisions visible and product-owned.

## HiveCore Fit

HiveCore can surface VulnTriage health, capabilities, run history, and ranked security pressure. It should treat VulnTriage as the suite's security triage view while leaving alert reads and ranking logic inside the product.

## Standalone Repository

The PatchHive monorepo is the source of truth for VulnTriage development. The standalone [`patchhive/vulntriage`](https://github.com/patchhive/vulntriage) repository is an exported mirror of this directory.

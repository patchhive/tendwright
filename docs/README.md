# Tendwright Documentation

<p align="center">
  <img src="assets/patchhive3.png" width="120" alt="Tendwright by PatchHive" />
</p>

The index of every doc in this directory. Each product's own documentation is in
[products/](products/README.md), and its README is a short start that links there.

## Where to look

| You want to | Read |
| --- | --- |
| Set up a new Tendwright | [First run](first-run.md) |
| Run one product | The product's README, then its doc below |
| Know which GitHub permissions to give | [GitHub token scopes](github-token-scopes.md) |
| Look up a setting | [Configuration standards](CONFIGURATION_STANDARDS.md), and the product's doc |
| Use a product's API | The API part of its doc, and the [API contract](product-api-contract-v1.md) |
| Understand how it all fits together | [Suite backend](suite-backend-direction.md), then [HiveCore architecture](hivecore-architecture.md) |
| Know what is allowed to write to GitHub | [Platform guardrails](platform-guardrails.md) and [Repository safety and PR budgets](hivecore-repository-safety-and-pr-budgets.md) |
| Release something | [Releasing the images](releasing.md) for images, or the [release checklist](release-checklist.md) for packages and mirrors |
| Add a product | [Product starter workflow](product-starter-workflow.md) |

Many docs also describe plans. There, a line under the heading says whether a part is
**built**, **partial** or **proposed**.

## Products

| Product | README | Doc |
| --- | --- | --- |
| RepoReaper | [README](../products/repo-reaper/README.md) | [RepoReaper](products/repo-reaper.md) |
| SignalHive | [README](../products/signal-hive/README.md) | [SignalHive](products/signal-hive.md) |
| ReviewBee | [README](../products/review-bee/README.md) | [ReviewBee](products/review-bee.md) |
| TrustGate | [README](../products/trust-gate/README.md) | [TrustGate](products/trust-gate.md) |
| RepoMemory | [README](../products/repo-memory/README.md) | [RepoMemory](products/repo-memory.md) |
| FailGuard, a part of RepoMemory | none | [FailGuard](products/failguard.md) |
| MergeKeeper | [README](../products/merge-keeper/README.md) | [MergeKeeper](products/merge-keeper.md) |
| FlakeSting | [README](../products/flake-sting/README.md) | [FlakeSting](products/flake-sting.md) |
| DepTriage | [README](../products/dep-triage/README.md) | [DepTriage](products/dep-triage.md) |
| VulnTriage | [README](../products/vuln-triage/README.md) | [VulnTriage](products/vuln-triage.md) |
| RefactorScout | [README](../products/refactor-scout/README.md) | [RefactorScout](products/refactor-scout.md) |
| ReleaseSentry | [README](../products/release-sentry/README.md) | [ReleaseSentry](products/release-sentry.md) |
| HiveCore | [README](../products/hive-core/README.md) | [HiveCore](products/hive-core.md) |

## Running Tendwright

| Doc | What it covers |
| --- | --- |
| [First run](first-run.md) | From a checkout to the front page, in four steps. |
| [Image distribution](image-distribution.md) | The Tendwright image and one image per product: running, updating and mounting folders. |
| [GitHub token scopes](github-token-scopes.md) | The narrowest token for each product. |
| [Configuration standards](CONFIGURATION_STANDARDS.md) | How settings are named, the shared ones, and where a name breaks the rule. |
| [ChatGPT subscription AI](chatgpt-subscription-ai.md) | Using a ChatGPT subscription through the official Codex tools. |

## How it works

| Doc | What it covers |
| --- | --- |
| [Suite backend](suite-backend-direction.md) | One process for all twelve products, and the rules that keep it one. |
| [HiveCore architecture](hivecore-architecture.md) | The canonical design of HiveCore. |
| [Autonomous maintenance loop](autonomous-maintenance-loop.md) | From a mandate to a pull request and what is learned from it, with what is still missing. |
| [Suite runs and fix capabilities](suite-runs-and-fix-capabilities.md) | Runs across products, and the plan for one queue of fixes. |
| [Maintainer engagement loop](maintainer-engagement-loop.md) | What happens when a maintainer answers on GitHub. |
| [Product operating modes](product-operating-modes.md) | Work on a target you name, or on one that a product finds. |
| [Shared product scheduling](shared-scheduling-architecture.md) | How products keep and run their schedules. |
| [Shared Squad architecture](shared-squad-architecture.md) | RepoReaper's team of agents, and the plan to share it. |
| [Product API contract v1](product-api-contract-v1.md) | The routes and shapes that every product's backend has. |
| [SQLite connection strategy](sqlite-connection-strategy.md) | How a backend pools its connections to its database file. |
| [Specialist UI architecture](specialist-ui-architecture.md) | How a specialist's page is built, and what it shares. |

## Safety

| Doc | What it covers |
| --- | --- |
| [Platform guardrails](platform-guardrails.md) | The rules for every product. |
| [Repository safety and PR budgets](hivecore-repository-safety-and-pr-budgets.md) | Opt-outs, trusted repositories, and how many pull requests may be open. |
| [Security policy](../SECURITY.md) | How to report a security problem. |

## The registry

| Doc | What it covers |
| --- | --- |
| [PatchHive Registry](patchhive-registry.md) | The public opt-out list, the record of PatchHive's own pull requests, and the plans for more. |
| [Hosting the registry](registry-hosting.md) | Putting it online, watching it, and restoring it. |

## Releasing

| Doc | What it covers |
| --- | --- |
| [Releasing the images](releasing.md) | Versions, tags, signatures, security rebuilds and rollback. |
| [Release checklist](release-checklist.md) | npm packages, shared crates and standalone mirrors. |
| [Product export workflow](product-export-workflow.md) | How a product is copied to a repository of its own. |

## Working on Tendwright

| Doc | What it covers |
| --- | --- |
| [Contributing](../CONTRIBUTING.md) | How to propose a change. |
| [Product starter workflow](product-starter-workflow.md) | Making a new product from the starter. |
| [Product README template](PRODUCT_README_TEMPLATE.md) | What a product's README holds, with the standard for its safety boundary. Read it before you write one. |
| [Product naming strategy](product-naming-strategy.md) | How products are named, and how to rename one safely. |

Two checks run on every pull request:

- `npm run check:suite-drift`: the list of products, their docs and the release scripts agree.
- `npm run check:docs`: links work, this index is complete, designs say how much is built, and
  the settings, scripts and release commands that the docs name are real. It can't tell whether
  a sentence is true.

## Decisions

Design decisions, each with its reasons.

- [Decision 1: hybrid distribution](decisions/0001-hybrid-distribution.md). One build for Tendwright and for the product images, what blocks publication, and the plan.
- [Decision 2: one sign-in](decisions/0002-one-sign-in.md). One key and one browser session for all of Tendwright, and what happens to a product's own key.

When a discussion comes to a decision about architecture, a product, a contract, a workflow or
safety, write it down here before anyone builds it. Leave an open question marked as open.

## Plans

| Doc | What it covers |
| --- | --- |
| [Future plans](FUTURE_PLANS.md) | A scratchpad of ideas. |
| [Future product opportunities](future-product-opportunities.md) | Possible products, what they overlap with, and which come first. Also MaintainerBot, the suite as a service for Rust crates. |
| [Email and agentic webmail](inbound-email-architecture.md) | A design for reading and answering mail. |

## Archive

Dated reviews and superseded designs. They say what was true then, not what is true now.

| Doc | What it was |
| --- | --- |
| [Repository review, 2026-07-31](archive/repo-review-2026-07-31.md) | The code, docs and packaging of the whole repository. |
| [Full review, 2026-07-31](archive/code-review-2026-07-31.md) | Ten findings, each reproduced. |
| [Security, performance and safety review, 2026-08-03](archive/security-performance-safety-review-2026-08-03.md) | The unified backend, dependencies and releases. |
| [Public release readiness, 2026-06-30](archive/public-release-readiness.md) | The checks before this repository became public. |
| [First-stack readiness, 2026-05-15](archive/hivecore-first-stack-readiness.md) | HiveCore's first test with three products. |
| [Suite bootstrap wizard, 2026-05-05](archive/hivecore-suite-bootstrap-wizard.md) | An earlier design for the first run. |

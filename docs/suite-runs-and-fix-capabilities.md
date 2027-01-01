# Suite Runs And Fix Capabilities

**Status: partial.** Runs across products work. One queue of fixes from every product is proposed.

Tendwright's long-term system shape is not just a set of dashboards. HiveCore should eventually coordinate the whole suite: scan broadly, combine product evidence, identify eligible fixes, and dispatch approved product-owned repair actions.

The core model is:

- every product can scan
- some products can fix
- every fix is explicit, auditable, and routed through shared suite rules

This lets PatchHive become one coherent maintenance system without flattening the specialist products into one generic agent.

Each section says where it stands:

- **Built:** it's in the code on `main`.
- **Partial:** some of it is, and the section says what isn't.
- **Proposed:** a design. Nothing does it yet.

RepoReaper is the only product that fixes anything today.

## Suite Run

**Status: partial.** HiveCore runs ordered steps across products, hands targets from one step to
the next, and stops at a failed gate: see
[HiveCore architecture 3.11](hivecore-architecture.md#311-declarative-pipelines-over-the-existing-run-contract).
Its conductor takes SignalHive's findings to RepoReaper. Steps 4 to 7 below, one queue of
findings from every product with fixes to approve from it, are proposed.

A suite run is a HiveCore-owned orchestration run that asks enabled products to perform their product-owned scans against a shared target, schedule, or discovery scope.

Example flow:

1. HiveCore creates a suite run.
2. Enabled products scan in parallel or in dependency order.
3. Each product saves its own run detail and returns normalized run summaries.
4. The suite backend builds a single findings queue from product outputs.
5. Findings advertise their source product, target repo, severity, confidence, evidence, and fix eligibility.
6. HiveCore shows the operator what was found and what can be done.
7. The operator can approve individual fixes, a filtered fix batch, or a policy-constrained automated fix lane.
8. Product-owned fix actions run in isolated clones or workspaces.
9. TrustGate, RepoMemory, MergeKeeper, FlakeSting, and ReleaseSentry provide validation where relevant.
10. PatchHive opens clearly attributed pull requests only after the product's quality gates pass.

Suite runs should not require products to share private databases. Products keep their own evidence and expose enough normalized metadata for HiveCore to coordinate.

## Scan Versus Fix

**Status: built,** as a rule. Every action declares its effect and its approval.

Scanning should remain read-only by default.

Fixing should be a separate action with its own capability metadata, approval requirements, scopes, and run history.

That separation matters because it keeps low-friction discovery safe while still letting PatchHive become action-capable when confidence is high.

Recommended vocabulary:

- `scan`
  Read-only discovery or analysis.
- `finding`
  A normalized item discovered during a scan.
- `fix`
  A product-owned mutating action that attempts to resolve one finding or a bounded group of findings.
- `validation`
  Post-fix evidence such as tests, TrustGate review, merge readiness, CI health, or release readiness.
- `handoff`
  A product explicitly passing context to another product before action.

Normal product screens should keep scan and fix controls visually distinct. A button that says "Scan repo" should never mutate code. A button that says "Create refactor PR", "Apply dependency update", or "Fix eligible finding" can mutate, but only after the approval and guardrail path is visible.

## Suite Schedules

**Status: proposed.** Today each product keeps and runs its own schedules, through shared code:
see [Shared product scheduling](shared-scheduling-architecture.md). HiveCore has no schedule
board. What follows would come on top of that and never replace a product's own schedules.

HiveCore would show one board of every product's schedules, and could add schedules for a suite
run.

A suite schedule is a saved trigger for a product-owned action:

- read-only scan schedules can run automatically when policy allows
- mutating fix schedules should normally queue approval before dispatch
- each scheduled execution creates a normal product run and a suite event
- schedule history should link to the exact product run detail
- missed, skipped, blocked, or failed scheduled executions should be visible

Products should advertise which actions are scheduleable through capability
metadata. Scheduleability does not bypass product safety boundaries; it only
means the suite backend can trigger that action on a cadence.

Products already advertise `scheduleable`. `default_cadences` below is proposed:

```json
{
  "id": "run_scan",
  "label": "Run scan",
  "scheduleable": true,
  "effect": { "kind": "writes_local_state" },
  "approval": "automatic",
  "default_cadences": ["daily", "weekly"],
  "credential_requirements": ["github:metadata:read"],
  "required_scopes": ["actions:dispatch"]
}
```

Recommended execution rules:

- Manual runs and scheduled runs share the same run ID format.
- Scheduled runs should include `trigger_type: "schedule"` and `schedule_id`.
- A disabled product, unhealthy product, missing credential, denylist hit, or
  approval requirement should create a skipped/blocked event, not a silent no-op.
- HiveCore should let the operator pause all schedules, pause a product's
  schedules, or pause one schedule.
- A product's own schedule routes stay. It has to work alone, too.

## Product Roles

**Status: proposed,** apart from RepoReaper's fixes, TrustGate's gate and RepoMemory's context.

Products should keep their specialist identity inside the suite run.

Suggested long-term ownership:

| Product | Suite role | Fix posture |
| --- | --- | --- |
| SignalHive | Discover maintenance pressure and candidate repos | Usually no direct fixes; hands candidates to specialist products |
| ReviewBee | Turn review feedback into actionable follow-up work | Can eventually apply selected review follow-ups or hand them to RepoReaper |
| TrustGate | Gate risky diffs and enforce policy | Should not directly fix; it approves, warns, or blocks fixes |
| RepoMemory | Provide durable conventions and failure lessons | Should not directly fix; it supplies context and policy memory |
| RepoReaper | Generate bug-fix patches and PRs | Primary autonomous code-fix product |
| MergeKeeper | Decide and repair merge readiness | Can eventually rebase/update PRs where permissions allow |
| FlakeSting | Detect flaky CI and test instability | Can eventually quarantine or repair flaky tests when confidence is high |
| DepTriage | Rank dependency update work | Can eventually open dependency update PRs |
| VulnTriage | Rank security findings | Can eventually fix dependency vulns or hand code vulns to RepoReaper |
| RefactorScout | Find safe cleanup opportunities | Can eventually create refactor PRs from selected leads |
| ReleaseSentry | Decide release readiness | Usually no direct fixes; can trigger release checklist remediation or handoffs |
| HiveCore | Control plane and suite-run orchestrator | Coordinates dispatch; should not bypass product-owned rules |

The rule is not "every product must mutate code." The rule is: if a product naturally owns a fix type, it should eventually advertise a fix action for that type.

## Fix Eligibility

**Status: proposed.** No product marks a finding this way yet.

Every finding in a suite queue should be able to describe whether it can be fixed.

Minimum fields:

```json
{
  "finding_id": "finding_01",
  "source_product": "refactor-scout",
  "target": {
    "repo": "owner/repo",
    "branch": "main"
  },
  "title": "Extract helper from long function",
  "summary": "Function spans 132 lines.",
  "confidence": 0.82,
  "severity": "medium",
  "fix_eligible": true,
  "fix_owner_product": "refactor-scout",
  "fix_action_id": "create_refactor_pr",
  "requires_approval": true,
  "required_scopes": ["github:contents:write", "github:pull_requests:write"],
  "evidence_paths": ["/api/products/refactor-scout/runs/run_123"]
}
```

Products can return richer product-specific data in `raw`, but HiveCore should not need product-specific translation to know whether a finding is actionable.

## Cross-Product Work-Candidate Handoff

**Status: proposed.** What is built is narrower: a product can send findings to HiveCore's
`POST /work-items/findings`, each with the action it proposes. No product has an
`evaluate_work_candidate` action.

A finding does not need to originate as a GitHub issue, and the product that
finds work does not always own the write path. RefactorScout, VulnTriage,
DepTriage, FlakeSting, ReviewBee, SignalHive, and future read-only specialists
should be able to request evaluation by RepoReaper or another advertised fix
owner without duplicating patch execution.

The handoff is a typed work candidate, not a patch instruction or authorization:

```json
{
  "schema_version": "patchhive.work-candidate.v1",
  "candidate_id": "01JZ8Y7Q3N6S5Y2M0K4T9D1C8A",
  "idempotency_key": "refactor-scout:run_123:finding_01:0123456789abcdef:repo-reaper:evaluate_work_candidate",
  "created_at": "2026-07-24T22:30:00Z",
  "source": {
    "product": "refactor-scout",
    "run_id": "run_123",
    "finding_id": "finding_01"
  },
  "target": {
    "repo": "owner/repo",
    "branch": "main",
    "assessed_commit": "0123456789abcdef"
  },
  "problem": {
    "title": "Extract duplicated validation helper",
    "summary": "The same validation branch appears in three runtime paths.",
    "affected_paths": ["src/api.rs", "src/worker.rs"]
  },
  "evidence": {
    "refs": [
      {
        "kind": "product_finding",
        "product": "refactor-scout",
        "run_id": "run_123",
        "finding_id": "finding_01"
      }
    ],
    "confidence": 0.82,
    "risk": "medium",
    "suggested_validation": ["cargo test", "cargo clippy --all-targets -- -D warnings"]
  },
  "requested_action": {
    "product": "repo-reaper",
    "action_id": "evaluate_work_candidate",
    "requires_approval": true
  }
}
```

Required behavior:

- The source product remains read-only and records that it emitted the handoff.
- Candidate IDs must be globally unique. HiveCore and the receiver deduplicate
  dispatch with `idempotency_key`; replaying one candidate must return the
  existing dispatch or terminal outcome instead of starting another patch or PR.
- Evidence references are typed suite-local identifiers. Receivers resolve them
  through authenticated product contracts and must never fetch an arbitrary URL
  supplied by a candidate.
- HiveCore verifies repository policy, advertised capability, action scopes,
  approval state, budgets, and product readiness before dispatch.
- Approval is a separate HiveCore record bound to the candidate ID,
  idempotency key, assessed commit, action, approver, timestamp, and optional
  expiration. A source product may request approval but cannot assert that its
  candidate has been approved.
- The receiving product fetches current repository evidence and compares it with
  `assessed_commit`. Stale, missing, contradicted, or already-fixed candidates
  stop without patch generation.
- Source confidence and suggested validation are inputs only. The receiving
  product owns plan confidence, test selection, isolation, TrustGate review,
  and the final no-write/draft/non-draft decision.
- The receiving run records the candidate ID and source run/finding IDs so the
  full chain remains navigable in HiveCore and future Maintenance Briefs.
- A handoff never grants GitHub write permission or weakens the receiving
  product's validation and approval policy.

Every dispatch records a normalized outcome alongside the receiving product's
normal run:

```json
{
  "candidate_id": "01JZ8Y7Q3N6S5Y2M0K4T9D1C8A",
  "idempotency_key": "refactor-scout:run_123:finding_01:0123456789abcdef:repo-reaper:evaluate_work_candidate",
  "receiving_run_id": "run_456",
  "status": "stale",
  "revalidated_commit": "fedcba9876543210",
  "reason": "The duplicated validation branches changed after assessment."
}
```

`status` is one of `accepted`, `stale`, `already_fixed`, `duplicate`,
`contradicted`, `rejected`, `failed`, or `completed`. Product-specific detail
remains in the receiving run, while the normalized outcome lets HiveCore close
the handoff and correlate it with later Maintenance Briefs.

Start with one selected candidate per dispatch. Batch handoffs should wait until
single-candidate revalidation, approval, stop reasons, and outcome correlation
are proven trustworthy.

## Fix Action Contract

**Status: partial.** RepoReaper's `run` follows this contract. `create_refactor_pr` is an example.

Fix actions should build on the existing `/capabilities` action dispatch contract.

Recommended action metadata:

```json
{
  "id": "create_refactor_pr",
  "label": "Create refactor PR",
  "method": "POST",
  "path": "/fix/refactor-pr",
  "description": "Create a small refactor PR for a selected RefactorScout lead.",
  "starts_run": true,
  "destructive": true,
  "effect": {
    "kind": "mutates_repository",
    "opens_pull_request": true
  },
  "approval": "operator_required",
  "credential_requirements": [
    "github:contents:write",
    "github:pull_requests:write"
  ],
  "required_scopes": [
    "actions:dispatch"
  ],
  "quality_gates": [
    "tests",
    "trust-gate",
    "repo-memory-context"
  ]
}
```

`quality_gates` is proposed. The other fields are part of the contract.

Fix actions should return a normal product run. The product owns the detailed evidence and state transitions, while HiveCore records the suite-level dispatch, approval, and result.

## Guardrails

**Status: partial.** RepoReaper follows these rules. No other product fixes anything yet.

Suite-level fixing must respect PatchHive's reputation and trust rules.

Required rules:

- All outbound PRs come from the PatchHive identity.
- PR bodies disclose the relevant PatchHive product and automation path.
- Products must honor allowlist, denylist, and opt-out policy before cloning, patching, or opening PRs.
- Fixes run in isolated clones or workspaces.
- Fixes should be small and product-specific.
- TrustGate should review generated diffs before PR creation when the fix mutates code.
- RepoMemory should provide conventions and FailGuard policy when available.
- MergeKeeper, FlakeSting, and ReleaseSentry should validate readiness where relevant.
- HiveCore should enforce suite-wide PR caps, confidence thresholds, and approval policy.
- Products should prefer no PR over weak output.

## Runtime Shape

**Status: partial.** The suite finding queue and suite schedules are proposed.

Every product runs in-process under `patchhive-backend`. There are no proxy routes.

The long-term backend should own:

- suite run records
- suite finding queue
- approval records
- dispatch logs
- product availability and health checks
- shared credentials and scopes
- suite schedules and schedule execution events
- suite-wide rate limits and PR caps

Products should own:

- product-specific scan logic
- product-specific fix logic
- evidence detail
- product run history
- validation specific to their domain

## Open Design Questions

- Should suite findings live only in suite tables, or should products also store normalized finding rows?
- Should HiveCore allow "fix all eligible findings" on day one, or only selected single-finding fixes first?
- How should batch approval policies be represented for trusted repos versus newly discovered repos?
- Which products should get write-capable fix actions first after RepoReaper?
- Should fix actions always open PRs, or can some create issues, comments, schedules, or configuration patches instead?

The direction is clear: PatchHive should scan like a suite, reason like a system, and fix through explicit product-owned actions.

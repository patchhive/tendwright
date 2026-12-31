# Decision 1: Ship Tendwright and separate product images from one build

- **Status:** accepted. Publication is on hold until the blockers below are cleared.
- **Decided by:** Jeremy, 2026-12-30
- **How it works in practice:** [Image distribution](../image-distribution.md)

## Decision

1. Tendwright ships as one suite image and as one image for each of eleven products. Both
   come from one codebase, one Dockerfile and one target list. The products are compiled
   into the unified backend as Cargo features.
2. Someone who installs only RepoReaper never has to know that Tendwright exists. Moving up
   means changing the image name and keeping the data volume.
3. A change rebuilds only the images it affects.
4. No older packaging is removed permanently until both forms have shipped and been measured.
5. An image is published only after every product in it has done its main job inside that
   image. A healthy container is not enough.
6. TrustGate becomes a shared engine crate. TrustGate, RepoReaper and the suite all use it.
   RepoReaper proves that it can review a patch before it spends anything on AI, then reviews
   the actual patch again before publishing.

## What a separate product carries inside it

Only three abilities move out of the product that owns them today. Everything else stays a
separate product.

| Ability | Where it goes | Why |
| --- | --- | --- |
| TrustGate's decision engine | RepoReaper, through the shared crate | It cannot safely publish a patch without a review |
| Public opt-out reader | Shared product core | An owner who opts out expects every installation to respect it |
| Limit on open pull requests | RepoReaper | Alone, it has no HiveCore to set one |

## HiveCore has no image of its own, on purpose

There are twelve products and eleven product images. HiveCore is the twelfth. It controls the
other products, so alone it has no main job to do. Tendwright is how HiveCore ships.

Someone who runs several separate products and wants HiveCore moves to Tendwright. Revisit
this if HiveCore is ever to manage products installed on several machines, which may be worth
building one day. The build can already compile HiveCore alone.

## The shared core stays one crate for now

In the last 41 changes to `main` before commit `0897f90`, 21 would have rebuilt all twelve
images. We replayed those changes against other ways of dividing the shared code:

| Approach | Images built, of 492 | Changes that rebuild all 12 |
| --- | --- | --- |
| Today | 279 | 21 |
| Shared core split into one crate per module | 272 | 20 |
| `package-lock.json` read separately for each page | 246 | 18 |
| Both | 239 | 17 |

One crate for each of the 25 modules is the best that any split along today's module lines
could do, and it saves 7 builds in 279. Eight changes touched the core. Seven of them changed
modules that every product uses, such as sign-in, SQLite and repository policy. The other causes
are dependency updates and the shared page libraries.

So we do not split the core to save builds. We read the npm lockfile per page first, which
saves more and touches only the selector. A split may still be right for clearer ownership.
Measure again after 40 more changes to `main`, or when a full rebuild takes over 15 minutes.
It took under 8 minutes on 4 cores.

The count assumes every changed module matters to each product that uses it, directly or
through another module. It does not try to divide a module.

## ARM64 is a supported target

Every image is built for x86-64 and 64-bit ARM, which covers Apple Silicon under Docker
Desktop, ARM servers and a Raspberry Pi with a 64-bit system. 32-bit ARM is not supported.

- All four pinned base images already include 64-bit ARM.
- GitHub's ARM runners are free for public repositories and have the same 4 cores and 16 GB,
  so each kind builds and is tested on its own hardware, without emulation.
- Publishing joins the two builds under one tag.
- Raspberry Pi 5 systems can use 16 KB memory pages, which break programs that include some
  builds of jemalloc. Ours uses the system allocator. A run on a real Pi is still required
  before we claim support for it.

## What a product must do before its image is published

`scripts/release-test/main-jobs.mjs` starts the image with one product enabled, asks for its
main job against a fake GitHub, and checks the answer and that it was saved. The image runs
unchanged: a test-only setting points it at the fake.

| Product | Main job in the test | State |
| --- | --- | --- |
| DepTriage | Ranks a vulnerable dependency as "update now" | passes |
| FlakeSting | Finds the step that fails in 3 of 10 runs | passes |
| MergeKeeper | Holds a pull request with an open review thread | passes |
| RefactorScout | Finds refactoring work in a mounted folder | passes, after a fix |
| ReleaseSentry | Judges a release from its CI and changelog | passes |
| RepoMemory | Learns from review feedback that repeats | passes |
| ReviewBee | Turns an open thread into a checklist item | passes |
| SignalHive | Finds a repository with stale bugs | passes |
| TrustGate | Reviews a pull request's diff | passes |
| VulnTriage | Ranks a vulnerability as "fix now" | passes |
| RepoReaper | Opens a reviewed draft pull request (`reaper-alone.mjs`) | passes |
| HiveCore | Starts jobs in RepoReaper and records what became of each (`hive-core.mjs`) | passes |

The first run found a fault that the health check had missed: RefactorScout refused every scan
in a container, because Docker makes each visitor look remote. The images now accept scans
from anyone with its key, so where it may scan is a release requirement of its own.
`scripts/release-test/scan-locations.mjs` checks 3 permitted and 13 prohibited locations in the
container, including links, `..` paths, `/proc` and the folder with the keys. It also checks a
wrong key, a saved schedule, and a container with nothing mounted.

Apart from RepoReaper's, which posts, pushes and asks a fake AI, the tests only read.
Before the first release, each product also runs once against a real test repository.

## Publication blockers

| Blocker | Holds back | State |
| --- | --- | --- |
| First key refused in containers, and lost on update | all | fixed with this record |
| RefactorScout refuses every scan in containers | RefactorScout, Tendwright | fixed with this record |
| No tested release path: versions, signatures, scheduled security rebuilds | all | fixed, see [Releasing images](../releasing.md) |
| ARM64 not run on a real Raspberry Pi | the claim of Pi support | open |
| MergeKeeper counts its own GitHub status and can hold itself | MergeKeeper, Tendwright | fixed |
| Separate installs never read the public opt-out list, so they ignore owners who opted out | RepoReaper, SignalHive, RefactorScout | fixed |
| The registry must serve the public opt-out list at `registry.patchhive.dev`, or RepoReaper writes nothing | RepoReaper, Tendwright | open: ready to host, see [Hosting the registry](../registry-hosting.md) |
| RepoReaper alone pays for a fix, then cannot publish it | RepoReaper | fixed |
| RepoReaper has no limit of its own on open pull requests | RepoReaper | fixed |
| RepoReaper can work from an old copy of a fork | RepoReaper, Tendwright | fixed |
| HiveCore can record a refused or failed run as finished, and the approved issue may not be the one fixed (#67, #68) | Tendwright | fixed |
| A crash or a lost reply can leave work without its result, or a pull request that nobody follows (#69, #106, #158, #159) | Tendwright | fixed |
| A two-repository scan can fail when findings share an id | Tendwright | fixed |
| One promoted FailGuard lesson affects every change in its repository (#201) | RepoMemory, Tendwright | fixed |
| A FailGuard lesson cannot be retired, can replace another one, and can cover a whole repository by accident (#131, #132) | RepoMemory, Tendwright | fixed |

## Remediation plan

Each step can ship alone. Nothing is published before step 4.

| Step | Work | Done when |
| --- | --- | --- |
| 1. First two images (done) | The build, first-key fix, main-job test and both processor types | Tendwright and MergeKeeper pass on x86-64 and ARM64 |
| 2. Opt-outs and small repairs (done) | The opt-out reader in the shared core, then MergeKeeper's own status, the old fork copy, shared finding ids, and the npm lockfile per page | An opted-out repository is refused by RepoReaper, SignalHive and RefactorScout alone, and each repair has a test that failed before it |
| 3. Remaining nine read-only images (done) | Add targets, main jobs and an opt-out check | Every image passes its main job, and SignalHive's and RefactorScout's images refuse an opted-out repository |
| 4. Release path (done, except the Raspberry Pi) | Version tags per product, one tag for both processors, signatures, scheduled rebuilds, a real-repository check, a run on a Raspberry Pi | A test release installs, updates and rolls back |
| 5. Publish MergeKeeper | Jeremy approves the first publication | A new user gets a real answer by following only the install page |
| 6. RepoReaper (done) | Shared TrustGate engine, checks before AI spending, a local pull request limit | The shared engine gives the same verdicts as TrustGate on a set with many safe and warning cases. Alone, it opens a reviewed draft pull request on the fake GitHub, and spends nothing when it could not publish |
| 7. Publish Tendwright | True results for work that HiveCore starts, plus a main-job test for HiveCore | Finished, failed and refused jobs each show as themselves. Done 2026-12-31 (pull requests 236 and 238); only publication is left |
| 8. Review older packaging | Measure real installs and updates of both forms | Jeremy decides what, if anything, to remove |

The other products can be published after step 5 as each one clears its own blockers.

## What this costs

- Every image waits for the slowest check that covers it, on two kinds of processor.
- Shared code changes still rebuild most images.
- Each product needs a main-job test that is kept up to date.
- Until step 8 there are two packaging systems to keep working.

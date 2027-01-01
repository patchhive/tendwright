# Image Distribution

Tendwright ships in two forms from one codebase and one build:

- **Tendwright**: every product, with HiveCore at `/` and each other product at
  `/apps/<slug>/`.
- **One image per product**: that product only, for someone who has no interest in the
  rest. HiveCore has no image of its own, because it controls the others.

[Decision 1](decisions/0001-hybrid-distribution.md) records why, what blocks publication and
the plan.

Both are the unified backend. Each product is a Cargo feature of
`services/patchhive-backend`, so a product image contains only that product's code. The
web page is inside the image, so there is one container and one port.

`docker/bake.hcl` lists Tendwright and eleven product images: `deptriage`, `flakesting`,
`mergekeeper`, `refactorscout`, `releasesentry`, `repomemory`, `reporeaper`, `reviewbee`,
`signalhive`, `trustgate` and `vulntriage`. Nothing publishes any of them yet. [Releasing images](releasing.md) covers versions, signatures and rollback.
The older packaging stays until both forms have shipped: each product's compose file with
`docker/backend-product.Dockerfile` and its page's Dockerfile, and the exports.

## Build and run

```bash
docker buildx bake --file docker/bake.hcl --load mergekeeper
docker run --detach --name mergekeeper --publish 127.0.0.1:8100:8100 \
  --volume mergekeeper:/var/lib/patchhive \
  --env PATCHHIVE_GITHUB_TOKEN_RO \
  ghcr.io/patchhive/mergekeeper:local
docker logs mergekeeper
```

For another product, use its name in place of `mergekeeper`. Without a name, the first
command builds every image.

Open `http://localhost:8100`, enter the setup code from the log, then generate a key and
save it. Tendwright's front page continues from there, as [First run](first-run.md) describes.

The volume holds the database and `patchhive.env`, which keeps the key. To update,
replace the container and keep the volume. To move up to Tendwright, do the same with
the `tendwright` image: the product's key and data carry over. This works for one
product. Data from two separate products needs `consolidate-databases`.

A folder mounted in place of the volume must be writable by user 10001.

RefactorScout can scan only what is mounted under `/checkouts`, for example
`--volume "$HOME/code:/checkouts:ro"`, or a GitHub repository. Anyone with its key can start
a scan there.

## The setup code

Creating the first key is normally allowed only from the same machine. Inside a
container every visitor looks remote, so that rule would refuse everyone. These images
log a random code while a product has no key, and the page asks for it. The code changes
at each start, is never saved, and cannot replace an existing key.

Tendwright has one key for every product, and a browser signs in once for all of them.
[Decision 2](decisions/0002-one-sign-in.md) explains this, and what happens to the key of a
product that moves up to Tendwright. To change Tendwright's key, replace
`PATCHHIVE_SUITE_API_KEY_HASH` in `patchhive.env` with the SHA-256 of a new one and restart.

## Which changes rebuild which images

`scripts/affected-images.mjs <base> <head>` prints the images a change affects. It reads
`Cargo.lock` and each page's `package.json`, so a new shared crate needs no edit there.
A product's own code affects its image and Tendwright. The shared core, the backend host
and shared page libraries affect every image that uses them.

The Images workflow builds the affected images on x86-64 and ARM64 machines. It starts each
one with `scripts/smoke-image.sh`, then `scripts/release-test/main-jobs.mjs` has each product
do its main job alone against a fake GitHub. For an image with RefactorScout,
`scripts/release-test/scan-locations.mjs` checks where it may and may not scan.
`scripts/release-test/opt-outs.mjs` checks that RepoReaper, SignalHive and RefactorScout, each
alone, leave a repository on the public opt-out list alone. `scripts/release-test/forks.mjs`
checks that RepoReaper works from current code and not from an old fork.
`scripts/release-test/reaper-alone.mjs` has RepoReaper alone fix an issue on a fake GitHub with
real git repositories and a git password. It must open one draft pull request with a saved,
`safe` review, and ask no AI when it could not publish or its pull request limit is reached.

`scripts/release-test/startup.mjs` starts the Tendwright image with every product, with each
product alone, and with two mixed selections. Each one must serve only what was selected, and
keep its keys and data when it is stopped, killed and replaced. The Frontend Build workflow
runs every `npm test` in the workspaces.

The images run unchanged in these tests. `PATCHHIVE_TEST_GITHUB_API_URL` points them at the
fake GitHub. It accepts only names that end in `.test`, which never exist on the internet, so
a mistake cannot send a real token to another server. Any other value stops the start.

`scripts/release-test/hive-core.mjs` has HiveCore start jobs in RepoReaper that finish, are refused
and fail. Each must show as itself, in HiveCore and in RepoReaper.

`scripts/release-test/mandate-loop.mjs` follows mandates in the Tendwright image from discovery
to the pull request's outcome, against a fake GitHub with real git repositories and a fake AI.
It is a baseline: it records what the suite does now, including known faults with their issue
numbers. A fix changes the recorded result, so update that scenario in `loop-scenarios.mjs` in
the same pull request.

## Add a product image

1. Copy the `mergekeeper` target in `docker/bake.hcl`, and add it to the default group. Use
   `base-git` only if the product runs `git`.
2. Give it a main job. The Images workflow fails for a
   product without one. The jobs are in `scripts/release-test/jobs.mjs`. If it only reads, add it to
   `scripts/release-test/real-github.mjs` too.
3. If it writes to repositories or picks them itself, add it to
   `scripts/release-test/opt-outs.mjs` and `scripts/check-image.sh`.

RepoReaper alone needs more settings than the others: `REPO_REAPER_GITHUB_TOKEN_RW`,
`BOT_GITHUB_USER`, `BOT_GITHUB_EMAIL`, and a key for an AI provider. Until they are there, it
refuses to start a run and says what is missing.

## Left out of these images

- Docker's command line, which only RepoReaper's opt-in test sandbox uses.
- Node and the local AI gateway. Use provider keys, or run the gateway separately.
- `consolidate-databases`.

`services/patchhive-backend/Dockerfile` still builds an image with the first and last of
these, without web pages.

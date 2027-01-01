# Releasing Images

How a tested image becomes a release that people install, check, update and roll back.
[Image distribution](image-distribution.md) covers what is in the images. npm packages and the
standalone mirrors have steps of their own, in the [release checklist](release-checklist.md).

**Nothing is published yet.** The Release workflow publishes only the images named in the
repository variable `APPROVED_IMAGES`, which only the owner can set. Without it, every run is a
rehearsal: the same steps against a registry that exists only during the run.

## Versions and tags

Each product has its own version, in `products/<product>/backend/Cargo.toml`. Tendwright's is in
`services/patchhive-backend/Cargo.toml`. Each product reports its version at `/health`.

| Tag | Example | Moves |
| --- | --- | --- |
| Fixed | `0.1.0-b42` | Never. Use it to go back to an exact build |
| Version | `0.1.0` | To a rebuild of the same code with security updates |
| Line | `0.1` | To the newest `0.1.x` |
| Newest | `latest` | To the newest version, never back to an older line |

A release candidate such as `0.2.0-rc.1` gets only the first two. Every tag covers x86-64 and
64-bit ARM.

## Release a product

1. Change the version in its `Cargo.toml`, run `cargo check` to update `Cargo.lock`, and merge.
2. Tag that commit on `main` and push the tag:

   ```bash
   git tag --annotate merge-keeper/v0.1.0 --message "MergeKeeper 0.1.0"
   git push origin merge-keeper/v0.1.0
   ```

   For the suite, use `tendwright/v0.1.0`. `scripts/tag-release.sh <product>` pushes the same kind
   of tag unless you add `--standalone-only`, so it starts an image release too.

The workflow refuses a tag that does not match the code or is not on `main`. Then it:

1. builds the image on both kinds of processor and runs every check in `scripts/check-image.sh`;
2. installs the older version, updates, rolls back and updates again on one data volume
   (`scripts/release-test/lifecycle.mjs`). The key and every saved run must survive, and each
   product does its main job after every move;
3. has each read-only product do its main job once on the real GitHub, reading this repository
   (`scripts/release-test/real-github.mjs`);
4. joins the two builds and releases them to a throwaway registry (`scripts/release/rehearse.sh`);
5. for an approved image only, copies the same bytes to `ghcr.io/patchhive`, signs them, checks the
   signature, and only then moves the tags (`scripts/release/publish.sh`).

To rehearse any image, run the Release workflow by hand. That never publishes.

## Approve an image

In the repository's settings, under Secrets and variables, Actions, Variables, set `APPROVED_IMAGES`
to the image names, such as `mergekeeper`. Take a name out to stop its releases and rebuilds.

GitHub keeps a new package private. After the first release, make it public in the package's
settings.

## Security updates

Each Monday the workflow rebuilds the newest release of every approved image on the newest build of
its base image, and tests it in the same way. It publishes the result only if a system package
changed. The product's code and version stay the same.

A fault in a Rust or npm package needs a new version, because the release's lockfiles decide those.

## Check a signature

With [cosign](https://docs.sigstore.dev/cosign/system_config/installation/) 3:

```bash
cosign verify \
  --certificate-oidc-issuer https://token.actions.githubusercontent.com \
  --certificate-identity-regexp '^https://github\.com/patchhive/tendwright/\.github/workflows/release\.yml@refs/(heads/main|tags/.+)$' \
  ghcr.io/patchhive/mergekeeper:latest
```

It proves that this repository's release workflow made the image. There is no signing key to leak:
GitHub vouches for the workflow, and each signature is recorded in a public log.

## Roll back

A user replaces the container with an older fixed tag and keeps the volume. The older version reads
the newer data as long as a database change only adds to it. The release test checks
one step back. Copy the volume before going back further.

To take a bad release away from new users, point the moving tags at the build before it:

```bash
docker buildx imagetools create \
  --tag ghcr.io/patchhive/mergekeeper:latest ghcr.io/patchhive/mergekeeper:0.1.0-b42
```

Then release a fixed version. Take the image out of `APPROVED_IMAGES` until then, or Monday's
rebuild will publish the bad version again.

## Check on a Raspberry Pi

We do not claim support for a Raspberry Pi until this has passed on a real one. It needs a 64-bit
system, Docker, Node.js 24, a clone of this repository, and the `mergekeeper-arm64` file from a
Release run:

```bash
mkdir registry && tar --extract --file mergekeeper-arm64.tar --directory registry
scripts/release/registry.sh pi 5000 registry
docker pull 127.0.0.1:5000/mergekeeper:arm64
scripts/check-image.sh 127.0.0.1:5000/mergekeeper:arm64
docker rm --force registry-pi
```

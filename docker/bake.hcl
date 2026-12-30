# docker buildx bake -f docker/bake.hcl [tendwright | mergekeeper ...]
#
# To add a product image, copy the mergekeeper target. Use base-git only if the product
# runs git. scripts/affected-images.mjs reads this file, so it needs no other change.
variable "REGISTRY" { default = "ghcr.io/patchhive" }
variable "TAG" { default = "local" }
variable "REVISION" { default = "" }

group "default" {
  targets = ["tendwright", "mergekeeper"]
}

target "_image" {
  context    = "."
  dockerfile = "docker/tendwright.Dockerfile"
  target     = "image"
  labels = {
    "org.opencontainers.image.source"   = "https://github.com/patchhive/tendwright"
    "org.opencontainers.image.licenses" = "MIT"
    "org.opencontainers.image.revision" = REVISION
  }
}

target "tendwright" {
  inherits = ["_image"]
  tags     = ["${REGISTRY}/tendwright:${TAG}"]
  args = {
    BASE     = "base-git"
    FEATURES = "suite"
    PRODUCTS = "all"
    HOME_APP = "hive-core"
    APPS     = "dep-triage flake-sting merge-keeper refactor-scout release-sentry repo-memory repo-reaper review-bee signal-hive trust-gate vuln-triage"
  }
}

target "mergekeeper" {
  inherits = ["_image"]
  tags     = ["${REGISTRY}/mergekeeper:${TAG}"]
  args = {
    BASE     = "base-plain"
    FEATURES = "merge-keeper"
    PRODUCTS = "merge-keeper"
    HOME_APP = "merge-keeper"
  }
}

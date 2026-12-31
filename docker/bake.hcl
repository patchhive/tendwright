# docker buildx bake -f docker/bake.hcl [tendwright | mergekeeper | ...]
#
# To add a product image, copy the mergekeeper target and add it to the default group. Use
# base-git only if the product runs git. scripts/affected-images.mjs reads this file.
variable "REGISTRY" { default = "ghcr.io/patchhive" }
variable "TAG" { default = "local" }
variable "REVISION" { default = "" }

group "default" {
  targets = [
    "tendwright",
    "deptriage",
    "flakesting",
    "mergekeeper",
    "refactorscout",
    "releasesentry",
    "repomemory",
    "reporeaper",
    "reviewbee",
    "signalhive",
    "trustgate",
    "vulntriage",
  ]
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

target "deptriage" {
  inherits = ["_image"]
  tags     = ["${REGISTRY}/deptriage:${TAG}"]
  args = {
    BASE     = "base-plain"
    FEATURES = "dep-triage"
    PRODUCTS = "dep-triage"
    HOME_APP = "dep-triage"
  }
}

target "flakesting" {
  inherits = ["_image"]
  tags     = ["${REGISTRY}/flakesting:${TAG}"]
  args = {
    BASE     = "base-plain"
    FEATURES = "flake-sting"
    PRODUCTS = "flake-sting"
    HOME_APP = "flake-sting"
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

target "refactorscout" {
  inherits = ["_image"]
  tags     = ["${REGISTRY}/refactorscout:${TAG}"]
  args = {
    BASE     = "base-git"
    FEATURES = "refactor-scout"
    PRODUCTS = "refactor-scout"
    HOME_APP = "refactor-scout"
  }
}

target "releasesentry" {
  inherits = ["_image"]
  tags     = ["${REGISTRY}/releasesentry:${TAG}"]
  args = {
    BASE     = "base-plain"
    FEATURES = "release-sentry"
    PRODUCTS = "release-sentry"
    HOME_APP = "release-sentry"
  }
}

target "repomemory" {
  inherits = ["_image"]
  tags     = ["${REGISTRY}/repomemory:${TAG}"]
  args = {
    BASE     = "base-plain"
    FEATURES = "repo-memory"
    PRODUCTS = "repo-memory"
    HOME_APP = "repo-memory"
  }
}

target "reporeaper" {
  inherits = ["_image"]
  tags     = ["${REGISTRY}/reporeaper:${TAG}"]
  args = {
    BASE     = "base-git"
    FEATURES = "repo-reaper"
    PRODUCTS = "repo-reaper"
    HOME_APP = "repo-reaper"
  }
}

target "reviewbee" {
  inherits = ["_image"]
  tags     = ["${REGISTRY}/reviewbee:${TAG}"]
  args = {
    BASE     = "base-plain"
    FEATURES = "review-bee"
    PRODUCTS = "review-bee"
    HOME_APP = "review-bee"
  }
}

target "signalhive" {
  inherits = ["_image"]
  tags     = ["${REGISTRY}/signalhive:${TAG}"]
  args = {
    BASE     = "base-plain"
    FEATURES = "signal-hive"
    PRODUCTS = "signal-hive"
    HOME_APP = "signal-hive"
  }
}

target "trustgate" {
  inherits = ["_image"]
  tags     = ["${REGISTRY}/trustgate:${TAG}"]
  args = {
    BASE     = "base-plain"
    FEATURES = "trust-gate"
    PRODUCTS = "trust-gate"
    HOME_APP = "trust-gate"
  }
}

target "vulntriage" {
  inherits = ["_image"]
  tags     = ["${REGISTRY}/vulntriage:${TAG}"]
  args = {
    BASE     = "base-plain"
    FEATURES = "vuln-triage"
    PRODUCTS = "vuln-triage"
    HOME_APP = "vuln-triage"
  }
}

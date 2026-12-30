#!/usr/bin/env node
// Print the bake options that replace the runtime base images with their newest builds, which
// is how a rebuild picks up security updates. The Debian release stays the same.
//
//   docker buildx bake --file docker/bake.hcl $(scripts/release/fresh-bases.mjs) mergekeeper
import { execFileSync } from "node:child_process";
import { readFileSync } from "node:fs";

const dockerfile = readFileSync("docker/tendwright.Dockerfile", "utf8");
for (const name of ["PLAIN_IMAGE", "GIT_IMAGE"]) {
  const [, tag] = dockerfile.match(new RegExp(`^ARG ${name}=(.+)@sha256:`, "m")) ?? [];
  if (!tag) throw new Error(`docker/tendwright.Dockerfile: ${name} needs a tag and a digest`);
  const digest = execFileSync("docker", ["buildx", "imagetools", "inspect", tag, "--format", "{{.Manifest.Digest}}"], { encoding: "utf8" }).trim();
  console.log(`--set=*.args.${name}=${tag}@${digest}`);
}

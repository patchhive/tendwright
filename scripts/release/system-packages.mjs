#!/usr/bin/env node
// List the Debian packages in which two images differ, for both processor types. A scheduled
// rebuild is worth publishing only when this prints something.
//
//   scripts/release/system-packages.mjs <image> <newer image>
import { execFileSync } from "node:child_process";
import { mkdtempSync, readdirSync, readFileSync, rmSync, statSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

const docker = (...args) => execFileSync("docker", args, { encoding: "utf8", stdio: ["ignore", "pipe", "inherit"] }).trim();

/** "name version" of every package. Debian keeps one list, and distroless one file each. */
function packages(image, platform) {
  const folder = mkdtempSync(join(tmpdir(), "packages-"));
  docker("pull", "--quiet", "--platform", platform, image);
  const container = docker("create", "--platform", platform, image);
  try {
    docker("cp", `${container}:/var/lib/dpkg`, folder);
    const files = readdirSync(folder, { recursive: true }).map(file => join(folder, file))
      .filter(file => /\/dpkg\/(status$|status\.d\/)/.test(file) && statSync(file).isFile());
    const found = files.flatMap(file => readFileSync(file, "utf8").split("\n\n")).flatMap(entry => {
      const name = entry.match(/^Package: (.+)$/m)?.[1];
      return name ? [`${name} ${entry.match(/^Version: (.+)$/m)?.[1]}`] : [];
    });
    if (!found.length) throw new Error(`${image} lists no packages`);
    return new Set(found);
  } finally {
    docker("rm", container);
    rmSync(folder, { recursive: true, force: true });
  }
}

const [before, after] = process.argv.slice(2);
if (!before || !after) {
  console.error("usage: scripts/release/system-packages.mjs <image> <newer image>");
  process.exit(2);
}
for (const platform of ["linux/amd64", "linux/arm64"]) {
  const [old, fresh] = [before, after].map(image => packages(image, platform));
  for (const item of old.difference(fresh)) console.log(`${platform} - ${item}`);
  for (const item of fresh.difference(old)) console.log(`${platform} + ${item}`);
}

#!/usr/bin/env node
// Print, as JSON, the docker/bake.hcl targets that differ between two commits.
//
//   scripts/affected-images.mjs <base> <head>
//   scripts/affected-images.mjs --all
//
// Which crates and packages a product uses comes from Cargo.lock, package-lock.json and the
// frontends' package.json, so no list here can go stale.
import { execFileSync } from "node:child_process";
import { readFileSync } from "node:fs";

const suiteProducts = lines(git("ls-tree", "--name-only", "HEAD", "products/")).map(path => path.split("/")[1]);

function git(...args) {
  return execFileSync("git", args, { encoding: "utf8", maxBuffer: 1 << 28 });
}

function lines(text) {
  return text.split("\n").filter(Boolean);
}

function show(commit, path) {
  try {
    return execFileSync("git", ["show", `${commit}:${path}`], {
      encoding: "utf8",
      maxBuffer: 1 << 28,
      stdio: ["ignore", "pipe", "ignore"],
    });
  } catch {
    return "";
  }
}

function parseLock(lock) {
  return lock.split("[[package]]").slice(1).map(block => {
    const field = name => block.match(new RegExp(`^${name} = "(.*)"$`, "m"))?.[1] ?? "";
    const list = block.match(/^dependencies = \[(.*?)^\]/ms)?.[1] ?? "";
    return {
      name: field("name"),
      version: field("version"),
      checksum: field("checksum"),
      dependencies: [...list.matchAll(/"(.+?)"/g)].map(match => match[1]),
    };
  });
}

/** Everything the image's program is built from: "name version checksum" -> name. */
function lockedPackages(lock, engines) {
  const byName = Map.groupBy(parseLock(lock), entry => entry.name);
  const host = byName.get("patchhive-backend")?.[0]?.dependencies ?? [];
  // The host lists every product. Follow only the ones this image compiles.
  const queue = [...engines, ...host.filter(name => !suiteProducts.includes(name))];
  const found = new Map();
  while (queue.length) {
    const [name, version] = queue.pop().split(" ");
    for (const entry of byName.get(name) ?? []) {
      const id = `${name} ${entry.version} ${entry.checksum}`;
      if ((version && version !== entry.version) || found.has(id)) continue;
      found.set(id, name);
      queue.push(...entry.dependencies);
    }
  }
  return found;
}

function localPackages(commit, product) {
  const manifest = JSON.parse(show(commit, `products/${product}/frontend/package.json`) || "{}");
  return Object.values({ ...manifest.dependencies, ...manifest.devDependencies })
    .filter(value => value.startsWith("file:"))
    .map(value => value.split("/").at(-1));
}

/** Everything a page is built from, as "path version integrity" lines. */
function pagePackages(commit, product) {
  const { packages } = JSON.parse(show(commit, "package-lock.json"));
  // Like Node: look in node_modules of this folder, then of each folder above it.
  const find = (from, name) => {
    for (let folder = from; ; folder = folder.includes("/") ? folder.slice(0, folder.lastIndexOf("/")) : "") {
      const path = `${folder && `${folder}/`}node_modules/${name}`;
      if (packages[path]) return packages[path].link ? packages[path].resolved : path;
      if (!folder) return undefined;
    }
  };
  const queue = [`products/${product}/frontend`];
  const found = new Set(queue);
  for (const path of queue) {
    const { dependencies, devDependencies, optionalDependencies, peerDependencies } = packages[path] ?? {};
    for (const name of Object.keys({ ...dependencies, ...devDependencies, ...optionalDependencies, ...peerDependencies })) {
      const next = find(path, name);
      if (!next || found.has(next)) continue;
      found.add(next);
      queue.push(next);
    }
  }
  return [...found].map(path => `${path} ${packages[path]?.version} ${packages[path]?.integrity}`).sort().join("\n");
}

function imageDiffers(image, base, head, files) {
  const engines = image.features.flatMap(name => (name === "suite" ? suiteProducts : [name]));
  const [before, after] = [base, head].map(commit => lockedPackages(show(commit, "Cargo.lock"), engines));
  if ([...before.keys()].sort().join() !== [...after.keys()].sort().join()) return true;

  const crates = new Set(after.values());
  const packages = new Set(image.pages.flatMap(product => localPackages(head, product)));
  if (files.includes("package-lock.json")
    && image.pages.some(page => pagePackages(base, page) !== pagePackages(head, page))) return true;

  return files.some(file => {
    const [top, name, part] = file.split("/");
    if (file.endsWith(".md")) return false;
    if (top === "products") {
      if (part === "backend") return engines.includes(name);
      if (part === "frontend") return image.pages.includes(name);
      return false;
    }
    if (top === "crates") return crates.has(name);
    if (top === "packages") return packages.has(name);
    if (top === "services") return name === "patchhive-backend";
    // A changed check must run, or a broken one is found only by the next product change.
    if (file.startsWith("scripts/release-test/")) return true;
    return [
      "Cargo.toml",
      "package.json",
      ".dockerignore",
      "docker/tendwright.Dockerfile",
      "docker/bake.hcl",
      "scripts/smoke-image.sh",
      ".github/workflows/images.yml",
    ].includes(file);
  });
}

/** The images in bake.hcl, read as text so that this runs without Docker. */
function images() {
  const source = readFileSync("docker/bake.hcl", "utf8");
  const found = [...source.matchAll(/^target "([^_"][^"]*)" \{(.*?)^\}/gms)].map(([, target, body]) => {
    const words = name => (body.match(new RegExp(`^\\s*${name}\\s*=\\s*"([^"]*)"`, "m"))?.[1] ?? "").split(/[ ,]+/).filter(Boolean);
    return { target, features: words("FEATURES"), pages: [...words("HOME_APP"), ...words("APPS")] };
  });
  if (!found.length || found.some(image => !image.features.length || !image.pages.length)) {
    throw new Error("docker/bake.hcl: every target needs FEATURES and HOME_APP");
  }
  return found;
}

const [base, head] = process.argv.slice(2);
if (base === "--all") {
  console.log(JSON.stringify(images().map(image => image.target)));
  process.exit();
}
if (!base || !head) {
  console.error("usage: scripts/affected-images.mjs <base> <head> | --all");
  process.exit(2);
}
const files = lines(git("diff", "--name-only", "--no-renames", base, head));
console.log(JSON.stringify(images().filter(image => imageDiffers(image, base, head, files)).map(image => image.target)));

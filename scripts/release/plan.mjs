#!/usr/bin/env node
// Decide what a release run builds, how it is tagged, and whether it may be published.
//
//   scripts/release/plan.mjs tag <product>/v1.2.3   a release
//   scripts/release/plan.mjs rebuild                the newest release of each approved image
//   scripts/release/plan.mjs rehearse <image> ...   everything except publishing
//
// APPROVED_IMAGES lists the images the owner allows to be published, such as "mergekeeper".
// Without it nothing is. BUILD is a number that no other run uses. Prints JSON.
import { execFileSync } from "node:child_process";
import { images } from "../images.mjs";

// The first commit that can build every image. It stands in for an older version until
// an image has had a release.
const FIRST_BUILDABLE = "c3192642e0b84f8508695bc5450304136331e499";

const git = (...args) => execFileSync("git", args, { encoding: "utf8" }).trim();
const STABLE = /^(\d+)\.(\d+)\.(\d+)$/;
const newestFirst = (a, b) => {
  const [x, y] = [a, b].map(version => version.match(STABLE).slice(1).map(Number));
  return y[0] - x[0] || y[1] - x[1] || y[2] - x[2];
};

const known = images().map(({ target, features: [feature] }) => ({
  image: target,
  product: feature === "suite" ? "tendwright" : feature,
  manifest: feature === "suite" ? "services/patchhive-backend/Cargo.toml" : `products/${feature}/backend/Cargo.toml`,
}));
const approved = (process.env.APPROVED_IMAGES ?? "").split(/[\s,]+/).filter(Boolean);
for (const image of approved) find("image", image);
const build = process.env.BUILD ?? "0";

function find(field, value) {
  const entry = known.find(item => item[field] === value);
  if (!entry) throw new Error(`No image is built for ${field} "${value}"`);
  return entry;
}

const versionAt = (ref, { manifest }) => git("show", `${ref}:${manifest}`).match(/^version = "(.+)"$/m)[1];

/** Released versions of a product, newest first, without release candidates. */
const released = ({ product }) => git("tag", "--list", `${product}/v*`).split("\n")
  .map(tag => tag.slice(product.length + 2)).filter(version => STABLE.test(version)).sort(newestFirst);

function release(entry, { ref, version, publish, rebuild = false }) {
  const versions = [...new Set([...released(entry), version].filter(item => STABLE.test(item)))].sort(newestFirst);
  const [, major, minor] = version.match(STABLE) ?? [];
  const moving = [version];
  if (major) {
    const line = `${major}.${minor}`;
    if (versions.find(item => item.startsWith(`${line}.`)) === version) moving.push(line);
    if (versions[0] === version) moving.push("latest");
  }
  const older = versions.find(item => item !== version && (!major || newestFirst(version, item) < 0));
  return {
    image: entry.image,
    product: entry.product,
    ref,
    version,
    rebuild,
    publish,
    // This tag never moves, so it is the one to go back to.
    fixed: `${version}-b${build}`,
    moving: moving.join(" "),
    previous: rebuild ? ref : older ? `${entry.product}/v${older}` : FIRST_BUILDABLE,
  };
}

const [mode, ...names] = process.argv.slice(2);
const [name] = names;
let releases;
if (mode === "tag") {
  const [, product, version] = name.match(/^(.+)\/v(\d+\.\d+\.\d+(?:-[0-9A-Za-z.-]+)?)$/) ?? [];
  const entry = known.find(item => item.product === product);
  if (!entry) {
    // Packages and crates use the same kind of tag, and have no image.
    releases = [];
  } else {
    const stated = versionAt(name, entry);
    if (stated !== version) throw new Error(`${name}: ${entry.manifest} says ${stated}. Change it there first.`);
    try {
      git("merge-base", "--is-ancestor", `${name}^{commit}`, "origin/main");
    } catch {
      throw new Error(`${name} is not on main, so nobody reviewed it as part of main.`);
    }
    releases = [release(entry, { ref: name, version, publish: approved.includes(entry.image) })];
  }
} else if (mode === "rebuild") {
  releases = approved.map(image => find("image", image)).flatMap(entry => {
    const [version] = released(entry);
    return version ? [release(entry, { ref: `${entry.product}/v${version}`, version, publish: true, rebuild: true })] : [];
  });
} else if (mode === "rehearse") {
  releases = names.map(item => find("image", item)).map(entry => (
    release(entry, { ref: git("rev-parse", "HEAD"), version: versionAt("HEAD", entry), publish: false })));
} else {
  console.error("usage: scripts/release/plan.mjs tag <tag> | rebuild | rehearse <image> ...");
  process.exit(2);
}
console.log(JSON.stringify(releases));

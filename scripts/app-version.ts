// The version on `main` is always the next release's, so that a release is
// only a matter of publishing what is already built and tested.
//
//   pnpm bump [<version>]               raise the version, by a patch if none is given
//   node scripts/app-version.ts check   fail if this change would land under a released version
//
// The version lives only in `[workspace.package]` of the root Cargo.toml.
// Cargo.lock repeats it for each crate of the workspace.

import { execFileSync } from "node:child_process";
import { readFileSync, writeFileSync } from "node:fs";
import process from "node:process";
import { appTag } from "./app-release-tag.ts";
import { workspaceVersion } from "./release-tag.ts";

export function nextPatch(version: string): string {
  const parts = /^(\d+)\.(\d+)\.(\d+)$/.exec(version);
  if (!parts) throw new Error(`${version} is not a version of three numbers`);
  return `${parts[1]}.${parts[2]}.${Number(parts[3]) + 1}`;
}

/** `cargoToml` with the workspace's version, and no other, set to `version`. */
export function withVersion(cargoToml: string, version: string): string {
  const table = /^\[workspace\.package\][^[]*/m.exec(cargoToml);
  if (!table) throw new Error("Cargo.toml has no [workspace.package]");
  const changed = table[0].replace(/^version\s*=\s*"[^"]*"/m, `version = "${version}"`);
  return cargoToml.replace(table[0], () => changed);
}

/** The commit `version` was released from, if it was. */
export function releasedFrom(version: string): string | undefined {
  const ref = `refs/tags/${appTag(version)}`;
  return read("git", "ls-remote", "--tags", "origin", ref).split("\t")[0] || undefined;
}

/** What to say of a change that carries a version already released. */
export function needsABump(version: string): string {
  return `${appTag(version)} is released. Run \`pnpm bump\`, so this change can be released once merged.`;
}

function fail(message: string): never {
  console.error(`✗ ${message}`);
  process.exit(1);
}

function read(command: string, ...args: string[]): string {
  return execFileSync(command, args, { encoding: "utf8" }).trim();
}

if (import.meta.main) {
  const path = new URL("../Cargo.toml", import.meta.url);
  const cargoToml = readFileSync(path, "utf8");
  const version = workspaceVersion(cargoToml);
  if (!version) fail("Cargo.toml has no version in [workspace.package]");
  const [command, wanted] = process.argv.slice(2);

  if (command === "bump") {
    const next = wanted ?? nextPatch(version);
    nextPatch(next); // Refuses what is not a version.
    writeFileSync(path, withVersion(cargoToml, next));
    // Only the workspace's own entries of Cargo.lock change.
    execFileSync("cargo", ["update", "--workspace", "--offline"], { stdio: "inherit" });
    console.log(`✓ ${version} → ${next}`);
  } else if (command === "check") {
    const released = releasedFrom(version);
    // The released commit itself is where the next change starts from.
    const isTheRelease =
      released === read("git", "rev-parse", "HEAD") && !read("git", "status", "--porcelain");
    if (released && !isTheRelease) fail(needsABump(version));
    console.log(`✓ ${version} is ${released ? "this release" : "not released yet"}`);
  } else {
    fail("usage: node scripts/app-version.ts bump [<version>] | check");
  }
}

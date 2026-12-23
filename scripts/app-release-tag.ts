// The new app's release tags: `node scripts/app-release-tag.ts app-v1.2.3` checks one.
// The new app (crates/app) and the Tauri app share the version in the root
// Cargo.toml but are released by tags of their own: `v1.2.3` releases the
// Tauri app (release-tag.ts), `app-v1.2.3` the new one.

import { readFileSync } from "node:fs";
import process from "node:process";
import { workspaceVersion } from "./release-tag.ts";
import type { TagCheck } from "./release-tag.ts";

/** What a tag of the new app starts with. The Tauri app's workflow runs on `v*`, which this is not. */
export const APP_TAG_PREFIX = "app-v";

export function appTag(version: string): string {
  return `${APP_TAG_PREFIX}${version}`;
}

export function checkAppReleaseTag(tag: string, cargoToml: string): TagCheck {
  const version = workspaceVersion(cargoToml);
  if (!version) {
    return { ok: false, error: "Cargo.toml has no version in [workspace.package]" };
  }
  if (tag !== appTag(version)) {
    return { ok: false, error: `tag ${tag} does not match the app version ${version}` };
  }
  return { ok: true, version };
}

/**
 * The tag of the new app's highest version among `tags`, if it has one; with
 * `below`, of the highest that is lower than that version.
 */
export function latestAppTag(tags: string[], below?: string): string | undefined {
  const limit = below === undefined ? undefined : numbers(appTag(below));
  return tags
    .flatMap((tag) => {
      const parts = numbers(tag);
      return parts && (!limit || compare(parts, limit) < 0) ? [{ tag, parts }] : [];
    })
    .sort((a, b) => compare(b.parts, a.parts))[0]?.tag;
}

function numbers(tag: string): number[] | undefined {
  return /^app-v(\d+)\.(\d+)\.(\d+)$/.exec(tag)?.slice(1).map(Number);
}

function compare(a: number[], b: number[]): number {
  const differs = a.findIndex((part, i) => part !== b[i]);
  return differs < 0 ? 0 : (a[differs] ?? 0) - (b[differs] ?? 0);
}

if (import.meta.main) {
  const tag = process.argv[2];
  if (!tag) {
    console.error("usage: node scripts/app-release-tag.ts <tag>");
    process.exit(1);
  }
  const cargoToml = readFileSync(new URL("../Cargo.toml", import.meta.url), "utf8");
  const check = checkAppReleaseTag(tag, cargoToml);
  if (!check.ok) {
    console.error(`✗ ${check.error}`);
    process.exit(1);
  }
  console.log(`✓ ${tag} matches the app version ${check.version}`);
}

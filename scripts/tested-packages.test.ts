import assert from "node:assert/strict";
import { test } from "node:test";
import { mayPublish, outdated } from "./tested-packages.ts";
import type { Run } from "./tested-packages.ts";

const passed: Run = {
  id: 1,
  path: ".github/workflows/ci.yml",
  conclusion: "success",
  repository: { id: 7 },
  head_repository: { id: 7 },
};

test("the packages of a run of CI that passed may be published", () => {
  assert.ok(mayPublish(passed));
});

test("a run that failed, was cancelled or is still going keeps its packages to itself", () => {
  for (const conclusion of ["failure", "cancelled", null]) {
    assert.ok(!mayPublish({ ...passed, conclusion }));
  }
});

test("a fork's run is never published, whatever it calls its files", () => {
  assert.ok(!mayPublish({ ...passed, head_repository: { id: 8 } }));
  assert.ok(!mayPublish({ ...passed, head_repository: null }));
});

test("another workflow's files are not CI's packages", () => {
  assert.ok(!mayPublish({ ...passed, path: ".github/workflows/other.yml" }));
});

test("packages fit only the release they were packed against", () => {
  const packed = { version: "0.1.4", previous: "app-v0.1.3" };
  assert.equal(outdated(packed, "app-v0.1.3"), undefined);
  assert.match(outdated(packed, "app-v0.1.4") ?? "", /against app-v0\.1\.3, .* app-v0\.1\.4/);
  assert.match(outdated(packed, undefined) ?? "", /latest is none/);
  assert.equal(outdated({ version: "0.1.0", previous: null }, undefined), undefined);
});

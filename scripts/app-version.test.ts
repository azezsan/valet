import assert from "node:assert/strict";
import { test } from "node:test";
import { nextPatch, withVersion } from "./app-version.ts";

test("the next version is a patch higher", () => {
  assert.equal(nextPatch("0.1.9"), "0.1.10");
});

test("a version that is not three numbers is refused", () => {
  assert.throws(() => nextPatch("0.2"), /0\.2 is not a version/);
  assert.throws(() => nextPatch("v0.2.0"));
});

test("only the workspace's own version is changed", () => {
  const cargoToml = `[workspace]
members = ["a"]

[workspace.package]
edition = "2024"
version = "0.1.2"

[workspace.dependencies.serde]
version = "1"
`;
  assert.equal(
    withVersion(cargoToml, "0.1.3"),
    cargoToml.replace('version = "0.1.2"', 'version = "0.1.3"'),
  );
});

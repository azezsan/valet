// Draws pictures of the new app's window for a person to look at, without
// opening a window: `pnpm app:pictures <recordings> <pictures> [names...]`.
// The recordings are any folder laid out as the app's: one folder per game.
// A name asks for the pictures that start with it, such as `editor`; none
// asks for all. macOS only: see crates/app/src/pictures.rs.

import { spawnSync } from "node:child_process";
import { resolve } from "node:path";
import process from "node:process";
import { withFfmpegOnPath } from "./ffmpeg.ts";

const [recordings, pictures, ...names] = process.argv.slice(2);
if (process.platform !== "darwin" || !recordings || !pictures) {
  console.error("usage, on macOS: pnpm app:pictures <recordings> <pictures> [names...]");
  process.exit(1);
}

const test = ["test", "-p", "recorder-app", "--", "--ignored", "pictures_of_the_app"];
const { status } = spawnSync("cargo", test, {
  stdio: "inherit",
  env: {
    ...withFfmpegOnPath(process.env),
    PICTURES_OF: resolve(recordings),
    PICTURES_IN: resolve(pictures),
    PICTURES_WANTED: names.join(" "),
  },
});
process.exit(status ?? 1);

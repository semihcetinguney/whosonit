#!/usr/bin/env node
// Starts the widget and leaves it running, also after the terminal closes.
import { spawn } from "node:child_process";
import { homedir } from "node:os";
import { fileURLToPath } from "node:url";

const app = spawn(fileURLToPath(new URL("whosonit-app.exe", import.meta.url)), {
  // Windows can't remove a folder that a running program was started in.
  cwd: homedir(),
  detached: true,
  stdio: "ignore",
});
app.on("error", (error) => {
  console.error(`whosonit could not start: ${error.message}`);
  process.exitCode = 1;
});
app.unref();

#!/usr/bin/env node
// Starts the widget and leaves it running, also after the terminal closes.
import { spawn } from "node:child_process";
import { homedir } from "node:os";
import { fileURLToPath } from "node:url";

const file = (name) => fileURLToPath(new URL(name, import.meta.url));
const [command, args] = process.platform === "darwin" ? ["/usr/bin/open", [file("whosonit.app")]] : [file("whosonit-app.exe"), []];

const app = spawn(command, args, {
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

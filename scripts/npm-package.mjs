// Makes the npm package in release/. Both apps are inside, so installing it downloads nothing else.
// Not on Windows: that would lose the mark that says that the Mac app can be run.
import { execSync } from "node:child_process";
import { copyFileSync, existsSync, mkdirSync } from "node:fs";
import { fileURLToPath } from "node:url";

const path = (name) => new URL(`../${name}`, import.meta.url);

if (process.platform === "win32") throw new Error("Make the npm package on a Mac.");
for (const app of ["npm/whosonit-app.exe", "npm/whosonit.app/Contents/MacOS/whosonit-app"]) {
  if (!existsSync(path(app))) throw new Error(`${app} is missing. npm run release makes it, on its own system.`);
}
for (const name of ["README.md", "LICENSE"]) copyFileSync(path(name), path(`npm/${name}`));
mkdirSync(path("release/"), { recursive: true });
execSync(`npm pack --pack-destination "${fileURLToPath(path("release"))}"`, { cwd: path("npm/"), stdio: "inherit" });

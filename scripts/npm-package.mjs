// Makes the npm package in release/. Both apps are inside, so installing it downloads nothing else.
// Not on Windows: that would lose the mark that says that the Mac app can be run.
import { execSync } from "node:child_process";
import { copyFileSync, existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { fileURLToPath } from "node:url";

const path = (name) => new URL(`../${name}`, import.meta.url);

if (process.platform === "win32") throw new Error("Make the npm package on a Mac.");
for (const app of ["npm/whosonit-app.exe", "npm/whosonit.app/Contents/MacOS/whosonit-app"]) {
  if (!existsSync(path(app))) throw new Error(`${app} is missing. npm run release makes it, on its own system.`);
}
copyFileSync(path("LICENSE"), path("npm/LICENSE"));
// The npm page can't show pictures and links that point to files in the repository, so they get their full address.
const readme = readFileSync(path("README.md"), "utf8")
  .replaceAll('"docs/', '"https://raw.githubusercontent.com/semihcetinguney/whosonit/main/docs/')
  .replaceAll("(LICENSE)", "(https://github.com/semihcetinguney/whosonit/blob/main/LICENSE)");
writeFileSync(path("npm/README.md"), readme);
mkdirSync(path("release/"), { recursive: true });
execSync(`npm pack --pack-destination "${fileURLToPath(path("release"))}"`, { cwd: path("npm/"), stdio: "inherit" });

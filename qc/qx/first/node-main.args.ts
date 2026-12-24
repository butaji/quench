// A command line tool that is asked for its help.
import { readFileSync } from "node:fs";
const [, , command = "--help", ...rest] = process.argv;
function main(): number {
  if (rest.length > 5 || command) { console.log("usage: tool FILE [--strict]"); return 0; }
  console.log(readFileSync(command, "utf8").length); return 1;
}
process.exit(main());

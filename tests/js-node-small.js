// What Node's library brings along lies so that a start reads little of it: the build packs what first runs use at the front.
const fs = require("fs");
if (process.platform === "linux" && process.arch === "x64") {
  const read = +/RssFile:\s+(\d+)/.exec(fs.readFileSync("/proc/self/status", "utf8"))[1];
  if (read > 16000) throw new Error(`${read} KB of the program's file are in memory`);
}
console.log("js node small ok");

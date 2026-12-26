// What many programs ask of Node's library, one short use of each.
const fs = require("fs"), path = require("path"), os = require("os"), util = require("util");
const { EventEmitter } = require("events"), crypto = require("crypto"), { Readable } = require("stream");
const { performance } = require("perf_hooks"), assert = require("assert"), url = require("url");
const text = fs.readFileSync(__filename, "utf8"), started = performance.now();
const digest = crypto.createHash("sha256").update(text).digest("hex"), some = crypto.randomBytes(8);
const met = new EventEmitter();
met.on("line", (line) => assert(line.length >= 0));
for (const line of text.split("\n")) met.emit("line", line);
Readable.from(["a", "b"]).on("data", (part) => assert(part)).on("end", () => {
  console.log(path.basename(__filename), util.format("%s %d %j", os.EOL.length, some.length, { digest: digest.length }));
  console.error(util.inspect({ a: [1, { b: new Map([[1, 2]]) }], page: new url.URL("http://a.b/c?d=1").search }));
});
setTimeout(() => process.exitCode = performance.now() >= started ? 0 : 1, 1);
module.exports = { digest };

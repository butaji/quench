const fs = require("node:fs");
const path = require("node:path");
const markdownIt = require("markdown-it");
const { runSync } = require("./lib/bench.cjs");

// markdown-it's own benchmark parses a README; this one parses the package's README.
const readme = fs.readFileSync(path.join(path.dirname(require.resolve("markdown-it/package.json")), "README.md"), "utf8");
const md = markdownIt();

runSync({ workload: "markdown-it-readme", package: "markdown-it@15.0.3", bytes: readme.length }, () => md.render(readme).length);

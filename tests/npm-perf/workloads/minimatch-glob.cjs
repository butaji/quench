const { minimatch } = require("minimatch");
const { runSync } = require("./lib/bench.cjs");

const paths = Array.from({ length: 80 }, (_unused, index) =>
  `src/${["lib", "app", "test"][index % 3]}/mod${index}/${["index.ts", "util.js", "spec.test.ts", "README.md"][index % 4]}`);
const patterns = ["src/**/*.ts", "**/*.{js,ts}", "src/test/**", "!**/*.md", "src/*/mod?/*.js"];

runSync({ workload: "minimatch-glob", package: "minimatch@10.2.6" }, (index) => {
  const pattern = patterns[index % patterns.length];
  return paths.filter((path) => minimatch(path, pattern)).length;
});

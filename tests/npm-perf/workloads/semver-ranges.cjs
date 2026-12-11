const semver = require("semver");
const { runSync } = require("./lib/bench.cjs");

const versions = Array.from({ length: 60 }, (_unused, index) =>
  `${index % 4}.${(index * 7) % 13}.${(index * 11) % 17}${index % 9 === 0 ? "-beta.1" : ""}`);
const ranges = ["^1.2.0", "~2.5.3", ">=0.9.0 <3.0.0", "1.x || 3.x", "*"];

runSync({ workload: "semver-ranges", package: "semver@7.8.5" }, (index) => {
  const range = ranges[index % ranges.length];
  const matching = versions.filter((version) => semver.satisfies(version, range)).length;
  const best = semver.maxSatisfying(versions, range);
  const sorted = semver.sort(versions.slice());
  return matching + (best ? semver.major(best) : 0) + semver.minor(sorted[sorted.length - 1]);
});

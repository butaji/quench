const _ = require("lodash");
const { runSync } = require("./lib/bench.cjs");

const records = Array.from({ length: 200 }, (_unused, index) => ({
  id: index, group: `g${index % 7}`, score: (index * 37) % 101, tags: [`t${index % 5}`, `t${index % 3}`],
}));

runSync({ workload: "lodash-collections", package: "lodash@4.18.1" }, (index) => {
  const groups = _.groupBy(records, "group");
  const top = _.take(_.orderBy(records, ["score", "id"], ["desc", "asc"]), 10);
  const tags = _.uniq(_.flatMap(records, "tags"));
  const merged = _.merge(_.cloneDeep(records[index % 200]), { extra: { round: index } });
  const sums = _.mapValues(groups, (rows) => _.sumBy(rows, "score"));
  return _.size(groups) + top[0].score + tags.length + merged.extra.round + sums.g0;
});

const { v4, v5, parse, stringify, validate } = require("uuid");
const { runSync } = require("./lib/bench.cjs");

const namespace = "6ba7b810-9dad-11d1-80b4-00c04fd430c8";

runSync({ workload: "uuid-generate", package: "uuid@9.0.1" }, (index) => {
  const random = v4();
  const named = v5(`name-${index & 255}`, namespace);
  if (!validate(random) || stringify(parse(named)) !== named) throw new Error("uuid round trip failed");
  return named.charCodeAt(index % 36) + random.length;
});

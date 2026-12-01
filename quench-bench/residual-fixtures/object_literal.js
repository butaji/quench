// An object literal of keys (`{runs: 0, elapsed: 0}`): an object of its site's class, each key a field.
function step(data) {
  if (data == null) return { runs: 0, elapsed: 0 };
  data.runs += 3;
  data.elapsed = data.elapsed + 0.5;
  return data;
}
const n = +process.argv[process.argv.length - 1];
let data = null;
for (let i = 0; i < n; i = (i + 1) | 0) data = step(data);
let big = 0;
if (data.elapsed > 2) big = 1;
let many = 0;
if (data.runs > 20) many = 1;
console.log("object_literal", many, big);

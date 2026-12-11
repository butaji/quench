// OPS_PER_ITER=8
// Primitive (S14, async/await chain): chain awaits eight async steps in a row, and main awaits one chain per
// iteration. Each await is a suspension of its async function, scheduled on the job queue, so the hot path is the
// resume of the same chain frames over and over. One op is one awaited step.
async function step(x) { return (Math.imul(x, 7) + 3) | 0; }
async function chain(x) {
  for (let k = 0; k < 8; k++) x = await step(x);
  return x;
}
async function main(n) {
  var sum = 0;
  for (var i = 0; i < n; i++) sum = (sum + await chain(i)) | 0;
  return sum;
}
const n = +process.argv[process.argv.length - 1];
main(n).then((s) => console.log("p78_async_chain " + s));

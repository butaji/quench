// OPS_PER_ITER=300000
// Primitive: harness-style work as V8 v7 base.js does it: Date.now timing, Math.log / Math.pow,
// array push, and console.log formatting. One op = one Math.log, Math.pow or push call;
// 100000 iterations per outer iteration. Date.now is called once per outer iteration (not counted).
// The per-iteration log line holds only integers, so JS and C print identical text.
const n = +process.argv[process.argv.length - 1];
var total = 0;
for (var k = 0; k < n; k++) {
  var t0 = Date.now();
  var arr = [];
  for (var i = 0; i < 100000; i++) {
    arr.push(Math.floor(Math.log(i + 1)) + Math.pow(i & 255, 2));
  }
  var s = 0;
  for (var j = 0; j < arr.length; j++) s = (s + arr[j]) | 0;
  total = (total + s) | 0;
  console.log("p6_harness_io iter " + k + " " + s + " " + (Date.now() - t0 >= 0 ? "ok" : "clock"));
}
console.log("p6_harness_io " + total);

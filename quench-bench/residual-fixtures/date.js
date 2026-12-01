// `new Date()` reads the clock once; a Date's arithmetic and relations read its time value (valueOf), and the
// time only moves forward. A Date is an object: truthy, and `typeof` names it so.
function work(n) {
  let sum = 0;
  for (let i = 0; i < n; i++) sum += i;
  return sum;
}
const n = +process.argv[process.argv.length - 1];
const start = new Date();
let elapsed = 0;
let runs = 0;
let total = 0;
for (let k = 0; elapsed < 1 || k < n; k++) {
  total += work(1000);
  runs++;
  elapsed = new Date() - start;
}
const later = new Date();
let forward = 0;
if (later >= start && later - start >= elapsed && elapsed * 1 >= 1) forward = 1;
let object = 0;
if (later && typeof later === "object" && typeof Date === "function") object = 1;
let enough = 0;
if (runs >= n && total > 0) enough = 1;
console.log("date", forward, object, enough);

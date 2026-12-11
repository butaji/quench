// OPS_PER_ITER=1000
// Primitive: a hot loop whose body is Math.imul with a computed second argument (`i ^ K`), called many times. Once the
// function is promoted after about 25 calls, the compiled loop accumulates a wrong int32 total (a constant offset per
// call), while the first calls stay right. The checksum is the sum of the kernel's results over the calls.
function hotKernel(n) {
  var acc = 0;
  for (var i = 0; i < n; i++) acc = (acc + Math.imul(i, i ^ 0x5bd1)) | 0;
  return acc;
}
const n = +process.argv[process.argv.length - 1];
var sum = 0;
for (var k = 0; k < n; k++) sum = (sum + hotKernel(1000)) | 0;
console.log("p82_imul_wrap_promoted " + sum);

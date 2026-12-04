// OPS_PER_ITER=1000000
// Primitive (S2, hot loop in a cold function): scanOnce runs once per process, and its body is one long integer loop.
// Nothing calls it again, so the only way the loop reaches compiled code is OSR in at the loop header.
function scanOnce(limit) {
  var h = 0x9e3779b9 | 0, x = 1;
  for (var i = 0; i < limit; i++) {
    x = (Math.imul(x, 1103515245) + 12345) | 0;
    h = ((h ^ x) + (h >>> 5)) | 0;
  }
  return h;
}
const n = +process.argv[process.argv.length - 1];
console.log("p67_osr_in_loop " + scanOnce(n * 1000000));

// OPS_PER_ITER=600000
// Primitive (S5, mutual recursion across tiers): evenSimple is a plain recursive function, and oddDecl recurses with
// it but contains a direct eval (a debug guard that never runs). The residual declines oddDecl, so each cross-tier
// call goes through the frame ABI while evenSimple itself stays compiled.
function evenSimple(n) { return n === 0 ? 0 : (n * 7 + oddDecl(n - 1)) | 0; }
function oddDecl(n) {
  if (n < 0) eval("console.log(n)");
  return n === 0 ? 0 : (n * 5 + evenSimple(n - 1)) | 0;
}
function runIter() {
  var s = 0;
  for (var j = 0; j < 3000; j++) s = (s + evenSimple(200 + (j & 31))) | 0;
  return s;
}
const n = +process.argv[process.argv.length - 1];
var sum = 0;
for (var i = 0; i < n; i++) sum = (sum + runIter()) | 0;
console.log("p69_mixed_tier_recursion " + sum);

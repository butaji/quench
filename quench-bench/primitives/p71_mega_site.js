// OPS_PER_ITER=1000000
// Primitive (S7, megamorphic call site, 12 classes): twelve constructors made by one factory, each with its own
// prototype and val method closing over its own k, so the site objs[j % 12].val() sees 12 receiver maps. The site
// must stay an indirect call through the callee table and not fall back to the interpreter.
function mk(k) {
  function C(x) { this.x = x; }
  C.prototype.val = function () { return this.x + k; };
  return C;
}
var Classes = [];
for (var k = 0; k < 12; k++) Classes.push(mk(k));
var objs = [];
for (var k = 0; k < 12; k++) objs.push(new Classes[k](k * 3 + 1));
function runIter() {
  var acc = 0;
  for (var j = 0; j < 1000000; j++) acc = (acc + objs[j % 12].val()) | 0;
  return acc;
}
const n = +process.argv[process.argv.length - 1];
var sum = 0;
for (var i = 0; i < n; i++) sum = (sum + runIter()) | 0;
console.log("p71_mega_site " + sum);

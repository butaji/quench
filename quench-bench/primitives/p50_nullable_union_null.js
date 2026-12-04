// OPS_PER_ITER=64000
// Primitive: a field that holds one of four constructors' objects or null (deltablue's determinedBy, a constraint or
// null), compared to null as the value of a `||` chain (BinaryConstraint.inputsKnown). One op = one known() call.
function Var(value) { this.value = value; this.mark = 0; this.stay = false; this.determinedBy = null; }
function Stay(v) { this.v = v; this.k = 1; }
function Edit(v) { this.v = v; this.k = 2; }
function Equal(a, b) { this.a = a; this.b = b; this.k = 3; }
function Scale(a, b) { this.a = a; this.b = b; this.k = 4; }
function known(v, mark) {
  return v.mark == mark || v.stay || v.determinedBy == null;
}
function runIter() {
  var vars = [], cs = [];
  for (var i = 0; i < 16; i++) vars.push(new Var(i));
  for (var k = 0; k < 64; k++) {
    var a = vars[k & 15], b = vars[(k + 5) & 15];
    if ((k & 3) == 0) cs.push(new Stay(a));
    else if ((k & 3) == 1) cs.push(new Edit(a));
    else if ((k & 3) == 2) cs.push(new Equal(a, b));
    else cs.push(new Scale(a, b));
    if (k < 16) vars[k].determinedBy = cs[k];
  }
  var acc = 0;
  for (var r = 0; r < 4000; r++)
    for (var j = 0; j < 16; j++) acc = (acc + (known(vars[j], r & 7) ? 1 : 0)) | 0;
  return acc;
}
const n = +process.argv[process.argv.length - 1];
var sum = 0;
for (var i = 0; i < n; i++) sum = (sum + runIter()) | 0;
console.log("p50_nullable_union_null " + sum);

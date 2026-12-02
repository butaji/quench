// OPS_PER_ITER=1022400
// Primitive: deltablue's OrderedCollection (growable array wrapper): add (push), at(i), size(), and remove(elm)
// as a scan-and-compact loop, then an indexed at() sweep. One op = one add, one at, or one remove scan step.
// 1800 rounds per outer iteration; each round: 64 adds, 8 removes scanning 64,62,...,50 elements, 48 at reads.
function OrderedCollection() {
  this.elms = new Array();
}
OrderedCollection.prototype.add = function (elm) {
  this.elms.push(elm);
};
OrderedCollection.prototype.at = function (index) {
  return this.elms[index];
};
OrderedCollection.prototype.size = function () {
  return this.elms.length;
};
OrderedCollection.prototype.remove = function (elm) {
  var index = 0, skipped = 0;
  for (var i = 0; i < this.elms.length; i++) {
    var value = this.elms[i];
    if (value != elm) {
      this.elms[index] = value;
      index++;
    } else {
      skipped++;
    }
  }
  for (var i = 0; i < skipped; i++)
    this.elms.pop();
};
function runIter() {
  var acc = 0;
  for (var r = 0; r < 1800; r++) {
    var oc = new OrderedCollection();
    for (var i = 0; i < 64; i++) oc.add((i * 7 + r) & 31);
    for (var k = 0; k < 8; k++) oc.remove((k * 3 + r) & 31);
    for (var j = 0; j < oc.size(); j++) acc = (acc + oc.at(j) * (j + 1)) | 0;
  }
  return acc;
}
const n = +process.argv[process.argv.length - 1];
var sum = 0;
for (var i = 0; i < n; i++) sum = (sum + runIter()) | 0;
console.log("p7_ordered_collection " + sum);

// OPS_PER_ITER=256000
// Primitive: splay's payload leaves, which hold most of its live bytes: { array: [0..9], string: 'String for key ' +
// key + ' in leaf node' }. A ring of 256000 leaves stays full (as splay's 8000 trees keep 32 leaves each), and each
// op replaces the oldest, so the program allocates far more than it keeps: peak memory must follow the live leaves (C keeps a
// leaf in 48 bytes plus its string), and the collector's work per op must stay small.
// One op = one leaf built and stored over the oldest.
function leaf(key) {
  return { array: [0, 1, 2, 3, 4, 5, 6, 7, 8, 9], string: 'String for key ' + key + ' in leaf node' };
}
var ring = [];
for (var j = 0; j < 256000; j++) ring.push(leaf(j));
function runIter() {
  var sum = 0;
  for (var k = 0; k < 256000; k++) {
    sum = (sum + ring[k].array[k % 10]) | 0;
    ring[k] = leaf(k);
  }
  return sum;
}
const n = +process.argv[process.argv.length - 1];
var total = 0;
for (var i = 0; i < n; i++) total = (total + runIter()) | 0;
console.log("p29_payload_leaves " + total);

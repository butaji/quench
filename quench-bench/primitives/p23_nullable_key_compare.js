// OPS_PER_ITER=26624
// Primitive: splay.js's sentinel-node tree. Node keys are Numbers in [0,1); every leaf links to one sentinel
// `new Node(null, null)` (key null), so the hot compares `key > cur.right.key` and `key < cur.left.key` read a
// Real against a Number-or-null key (NumberOptional) when the other side is the sentinel. Isolates splay_'s
// `key > current.right.key` compare on the nullable key field. One op = one tree call: insert or find.
function Node(key, value) {
  this.key = key;
  this.value = value;
  this.left = null;
  this.right = null;
}
function Tree() {
  this.nil = new Node(null, null);
  this.nil.left = this.nil;
  this.nil.right = this.nil;
  this.root = this.nil;
  this.probes = 0;
}
Tree.prototype.insert = function (key, value) {
  var node = new Node(key, value);
  node.left = this.nil;
  node.right = this.nil;
  if (this.root === this.nil) {
    this.root = node;
    return;
  }
  var cur = this.root;
  while (true) {
    if (key < cur.key) {
      if (cur.left === this.nil) {
        cur.left = node;
        return;
      }
      cur = cur.left;
    } else {
      if (cur.right === this.nil) {
        cur.right = node;
        return;
      }
      cur = cur.right;
    }
  }
};
Tree.prototype.find = function (key) {
  var cur = this.root, probes = 0;
  while (cur !== this.nil) {
    probes++;
    if (key > cur.key) {
      if (key > cur.right.key) probes++;
      cur = cur.right;
    } else if (key < cur.key) {
      if (key < cur.left.key) probes++;
      cur = cur.left;
    } else {
      this.probes += probes;
      return cur.value;
    }
  }
  this.probes += probes;
  return -1;
};
function runIter() {
  var t = new Tree(), seed = 1, h = 0;
  for (var i = 0; i < 2048; i++) {
    seed = (seed * 69069 + 1) | 0;
    t.insert((seed & 0x7fffffff) / 2147483648, i);
  }
  for (var r = 0; r < 8192; r++) {
    seed = (seed * 69069 + 1) | 0;
    var key = (seed & 0x7fffffff) / 2147483648;
    t.insert(key, r);
    var f = t.find(key);
    seed = (seed * 69069 + 1) | 0;
    var miss = (seed & 0x7fffffff) / 2147483648;
    var g = t.find(miss);
    h = (h * 31 + f + g) | 0;
  }
  return (h + t.probes) | 0;
}
const n = +process.argv[process.argv.length - 1];
var sum = 0;
for (var i = 0; i < n; i++) sum = (sum + runIter()) | 0;
console.log("p23_nullable_key_compare " + sum);

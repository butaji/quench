// OPS_PER_ITER=501024
// Primitive: splay.js SplayTree insert, find, remove, findGreatestLessThan and the top-down splay_ over {key, value, left, right} nodes, with keys from a deterministic int32 LCG (splay.js SplayRun shape without payloads). One op = one SplayTree call: 1024 prefill inserts, then 125000 rounds of four calls per outer iteration.
function SplayTree() {
}
SplayTree.prototype.root_ = null;
SplayTree.prototype.isEmpty = function () {
  return !this.root_;
};
SplayTree.prototype.insert = function (key, value) {
  if (this.isEmpty()) {
    this.root_ = new SplayTree.Node(key, value);
    return;
  }
  this.splay_(key);
  if (this.root_.key == key) {
    return;
  }
  var node = new SplayTree.Node(key, value);
  if (key > this.root_.key) {
    node.left = this.root_;
    node.right = this.root_.right;
    this.root_.right = null;
  } else {
    node.right = this.root_;
    node.left = this.root_.left;
    this.root_.left = null;
  }
  this.root_ = node;
};
SplayTree.prototype.remove = function (key) {
  if (this.isEmpty()) {
    throw Error('Key not found: ' + key);
  }
  this.splay_(key);
  if (this.root_.key != key) {
    throw Error('Key not found: ' + key);
  }
  var removed = this.root_;
  if (!this.root_.left) {
    this.root_ = this.root_.right;
  } else {
    var right = this.root_.right;
    this.root_ = this.root_.left;
    this.splay_(key);
    this.root_.right = right;
  }
  return removed;
};
SplayTree.prototype.find = function (key) {
  if (this.isEmpty()) {
    return null;
  }
  this.splay_(key);
  return this.root_.key == key ? this.root_ : null;
};
SplayTree.prototype.findMax = function (startNode) {
  var current = startNode;
  while (current.right) {
    current = current.right;
  }
  return current;
};
SplayTree.prototype.findGreatestLessThan = function (key) {
  if (this.isEmpty()) {
    return null;
  }
  this.splay_(key);
  if (this.root_.key < key) {
    return this.root_;
  } else if (this.root_.left) {
    return this.findMax(this.root_.left);
  } else {
    return null;
  }
};
SplayTree.prototype.splay_ = function (key) {
  if (this.isEmpty()) {
    return;
  }
  var dummy, left, right;
  dummy = left = right = new SplayTree.Node(null, null);
  var current = this.root_;
  while (true) {
    if (key < current.key) {
      if (!current.left) {
        break;
      }
      if (key < current.left.key) {
        var tmp = current.left;
        current.left = tmp.right;
        tmp.right = current;
        current = tmp;
        if (!current.left) {
          break;
        }
      }
      right.left = current;
      right = current;
      current = current.left;
    } else if (key > current.key) {
      if (!current.right) {
        break;
      }
      if (key > current.right.key) {
        var tmp = current.right;
        current.right = tmp.left;
        tmp.left = current;
        current = tmp;
        if (!current.right) {
          break;
        }
      }
      left.right = current;
      left = current;
      current = current.right;
    } else {
      break;
    }
  }
  left.right = current.left;
  right.left = current.right;
  current.left = dummy.right;
  current.right = dummy.left;
  this.root_ = current;
};
SplayTree.Node = function (key, value) {
  this.key = key;
  this.value = value;
};
SplayTree.Node.prototype.left = null;
SplayTree.Node.prototype.right = null;

function runIter() {
  var tree = new SplayTree(), seed = 1, h = 0;
  for (var i = 0; i < 1024; i++) {
    seed = (seed * 69069 + 1) | 0;
    tree.insert(seed & 0x7fffffff, i);
  }
  for (var r = 0; r < 125000; r++) {
    seed = (seed * 69069 + 1) | 0;
    var key = seed & 0x7fffffff;
    var g = tree.findGreatestLessThan(key);
    h = (h * 31 + (g === null ? -1 : g.key)) | 0;
    tree.insert(key, r);
    var removed = tree.remove(g === null ? key : g.key);
    h = (h * 31 + removed.key) | 0;
    var f = tree.find(key);
    h = (h * 31 + (f === null ? -1 : f.key)) | 0;
  }
  return h;
}
const n = +process.argv[process.argv.length - 1];
var sum = 0;
for (var i = 0; i < n; i++) sum = (sum + runIter()) | 0;
console.log("p17_splay_tree " + sum);

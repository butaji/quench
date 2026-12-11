// A prototype's `null` (`Node.prototype.left = null`) is where each object's field starts: a read before the
// object's own store sees `null`, and the store shadows it for that object only.
function Tree() {}
Tree.prototype.root = null;
function Node(key) { this.key = key; }
Node.prototype.left = null;
Node.prototype.right = null;
Tree.prototype.insert = function (key) {
  var node = new Node(key);
  if (this.root == null) { this.root = node; return; }
  var at = this.root;
  while (true) {
    if (key < at.key) {
      if (at.left == null) { at.left = node; return; }
      at = at.left;
    } else {
      if (at.right == null) { at.right = node; return; }
      at = at.right;
    }
  }
};
function depth(node) {
  if (node == null) return 0;
  var l = depth(node.left), r = depth(node.right);
  return ((l > r ? l : r) + 1) | 0;
}
function sum(node) { return node == null ? 0 : (node.key + sum(node.left) + sum(node.right)) | 0; }
const n = +process.argv[process.argv.length - 1];
const tree = new Tree();
var empty = tree.root == null ? 1 : 0;
for (var i = 0; i < n; i = (i + 1) | 0) tree.insert((i * 37) & 63);
console.log("prototype_defaults", empty, depth(tree.root), sum(tree.root), new Node(3).left == null ? 1 : 0);

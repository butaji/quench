// Splay, `splay_`: the node with a key becomes the root, by turns on the way down. 1000 nodes with fractions as keys.
function Node(key) {
  this.key = key;
  this.left = null;
  this.right = null;
}
function splay(root, key) {
  var dummy = new Node(0), left = dummy, right = dummy, current = root;
  while (true) {
    if (key < current.key) {
      if (!current.left) break;
      if (key < current.left.key) {
        var tmp = current.left;
        current.left = tmp.right;
        tmp.right = current;
        current = tmp;
        if (!current.left) break;
      }
      right.left = current;
      right = current;
      current = current.left;
    } else if (key > current.key) {
      if (!current.right) break;
      if (key > current.right.key) {
        var tmp = current.right;
        current.right = tmp.left;
        tmp.left = current;
        current = tmp;
        if (!current.right) break;
      }
      left.right = current;
      left = current;
      current = current.right;
    } else break;
  }
  left.right = current.left;
  right.left = current.right;
  current.left = dummy.right;
  current.right = dummy.left;
  return current;
}
function run(rounds) {
  var x = 7, root = new Node(0.5), sum = 0;
  for (var i = 0; i < 1000; i++) {
    x = (x * 1103 + 12345) % 65536;
    root = splay(root, x / 65536);
    var node = new Node(x / 65536);
    if (x / 65536 > root.key) {
      node.left = root;
      node.right = root.right;
      root.right = null;
    } else {
      node.right = root;
      node.left = root.left;
      root.left = null;
    }
    root = node;
  }
  for (var i = 0; i < rounds; i++) {
    x = (x * 1103 + 12345) % 65536;
    root = splay(root, x / 65536);
    sum += root.key;
  }
  return sum;
}
console.log(Math.floor(run(+scriptArgs[1])));

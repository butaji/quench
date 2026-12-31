var order = [16, 8, 24, 4, 12, 20, 28, 2, 6, 10, 14, 18, 22, 26, 30,
             1, 3, 5, 7, 9, 11, 13, 15, 17, 19, 21, 23, 25, 27, 29, 0];

function insert(root, node) {
  var at = root;
  for (;;) {
    if (node.key < at.key) {
      if (at.left === null) {
        at.left = node;
        return;
      }
      at = at.left;
    } else {
      if (at.right === null) {
        at.right = node;
        return;
      }
      at = at.right;
    }
  }
}

function find(root, key) {
  var at = root;
  while (at !== null && at.key !== key)
    at = key < at.key ? at.left : at.right;
  return at;
}

var rounds = Number(scriptArgs[1] || "0");
var checksum = 0;
for (var round = 0; round < rounds; round++) {
  var root = null;
  for (var i = 0; i < 31; i++) {
    var node = {key: (order[i] + round % 31) % 31, left: null, right: null};
    if (root === null) root = node;
    else insert(root, node);
  }
  for (var j = 0; j < 64; j++) {
    var found = find(root, (j * 13 + round % 41) % 41);
    checksum += found === null ? -1 : found.key;
  }
  root = null;
  node = null;
}
console.log(checksum);

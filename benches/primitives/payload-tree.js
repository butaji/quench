// Splay, `GeneratePayloadTree` at depth 5: a tree of 63 nodes whose 32 leaves hold an array and a string, built once per round into a ring of 64 slots.
// One step is one node built; the payload it replaces in its slot is dropped.
function GeneratePayloadTree(depth, tag) {
  if (depth == 0) {
    return {
      array: [0, 1, 2, 3, 4, 5, 6, 7, 8, 9],
      string: 'String for key ' + tag + ' in leaf node'
    };
  }
  return {
    left: GeneratePayloadTree(depth - 1, tag),
    right: GeneratePayloadTree(depth - 1, tag)
  };
}

function sumTree(n) {
  if (n.array) {
    var s = n.string.length;
    for (var k = 0; k < 10; k++) s += n.array[k];
    return s;
  }
  return sumTree(n.left) + sumTree(n.right);
}

var slots = [], rounds = +scriptArgs[1], total = 0, x = 7;
for (var r = 0; r < rounds; r++) {
  x = (x * 1103 + 12345) % 65536;
  slots[r % 64] = GeneratePayloadTree(5, String(x));
  total += sumTree(slots[r % 64]);
}
console.log(total);

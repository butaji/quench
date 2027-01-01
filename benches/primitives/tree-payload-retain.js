// Retain recent depth-five Splay payload trees, then read their arrays and tags.
function makePayload(depth, tag) {
  if (depth === 0) return {array: [0,1,2,3,4,5,6,7,8,9], string: 'String for key ' + tag + ' in leaf node'};
  return {left: makePayload(depth - 1, tag), right: makePayload(depth - 1, tag)};
}
function payloadSum(node, depth) {
  if (depth === 0) {
    var sum = node.string.length;
    for (var i = 0; i < node.array.length; i++) sum += node.array[i];
    return sum;
  }
  return payloadSum(node.left, depth - 1) + payloadSum(node.right, depth - 1);
}
var rounds = +scriptArgs[1], roots = new Array(64), sum = 0;
for (var i = 0; i < rounds; i++) {
  var slot = i % 64;
  roots[slot] = makePayload(5, String(i));
  sum += payloadSum(roots[slot], 5);
}
for (var i = 0, count = Math.min(rounds, 64); i < count; i++) sum += payloadSum(roots[i], 5);
console.log(sum);

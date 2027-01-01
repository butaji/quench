// Build and inspect each depth-five Splay payload tree, then drop it.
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
var rounds = +scriptArgs[1], saved = new Array(64), sum = 0;
for (var i = 0; i < rounds; i++) {
  var payload = makePayload(5, String(i));
  var value = payloadSum(payload, 5);
  sum += value;
  saved[i % 64] = value;
  payload = null;
}
for (var i = 0, count = Math.min(rounds, 64); i < count; i++) sum += saved[(rounds - count + i) % 64];
console.log(sum);

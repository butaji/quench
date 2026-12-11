function TreeNode(left, right) {
  this.left = left;
  this.right = right;
}

function bottomUpTree(depth) {
  if (depth > 0) {
    return new TreeNode(bottomUpTree(depth - 1), bottomUpTree(depth - 1));
  }
  return new TreeNode(null, null);
}

function itemCheck(node) {
  if (node.left !== null) {
    return 1 + itemCheck(node.left) + itemCheck(node.right);
  }
  return 1;
}

const N = 13;
const mindepth = 4;
const maxdepth = Math.max(mindepth + 2, N);
const stretchdepth = maxdepth + 1;
const stretchtree = bottomUpTree(stretchdepth);
console.log("stretch tree of depth " + stretchdepth + "\t check: " + itemCheck(stretchtree));

const longlivedtree = bottomUpTree(maxdepth);
for (let depth = mindepth; depth <= maxdepth; depth += 2) {
  const iterations = 1 << (maxdepth - depth + mindepth);
  let check = 0;
  for (let i = 0; i < iterations; i++) {
    check += itemCheck(bottomUpTree(depth));
  }
  console.log(iterations + "\t trees of depth " + depth + "\t check: " + check);
}
console.log("long lived tree of depth " + maxdepth + "\t check: " + itemCheck(longlivedtree));

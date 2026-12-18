// AWFY storage's node: an array of four children stored by index.
const N = Number(process.argv[2] || 0);
let total = 0;
const leaf = [1];
for (let i = 1; i <= N; i++) {
  const node = new Array(4);
  for (let j = 0; j < 4; j++) node[j] = leaf;
  total = total + node.length;
}
console.log(total);

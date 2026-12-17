// A write through an alias can change the storage form without adding a key.
function replace(alias, value) {
  alias.next = value;
}
function walk(node, alias, leaf) {
  let sum = 0;
  for (let i = 0; i < 120000; i++) {
    if (i === 40000) replace(alias, 3.125);
    if (i === 80000) replace(alias, leaf);
    const value = node.next;
    if (value === leaf) sum++;
    else if (value === 3.125) sum += 2;
  }
  return sum;
}
const leaf = {next: null};
const node = {next: leaf};
console.log(walk(node, node, leaf));
console.log(walk(node, {next: leaf}, leaf));

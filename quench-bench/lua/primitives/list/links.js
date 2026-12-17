// Same link order as links.lua. Only the dependency between the two reads changes.
const args = typeof process === 'undefined' ? scriptArgs.slice(1) : process.argv.slice(2);
const rounds = Number(args[0]);
const serial = args[1] === 'serial';
const stride = serial ? 1 : 2;
// Change only the first key every two nodes. Both read sites then see
// both shapes, while next stays at the same offset in every node.
const mixed = args[3] === 'mixed';
class Element {
  constructor(v) {
    if (mixed && (v & 2)) this.id = v;
    else this.val = v;
    this.next = null;
  }
}
const nodes = [];
for (let i = 0; i < 32; i++) nodes.push(new Element(i));
for (let i = 0; i < 32; i++) nodes[i].next = nodes[(i + stride) % 32];
// Keep the link in slot one and vary only the trailing storage.
if (args[2] === 'wide') {
  for (let i = 0; i < 32; i++) {
    nodes[i].pad1 = 0;
    nodes[i].pad2 = 0;
  }
}
let x = nodes[0], y = nodes[1];
if (serial) {
  for (let i = 0; i < rounds; i++) {
    x = x.next;
    x = x.next;
  }
} else {
  for (let i = 0; i < rounds; i++) {
    x = x.next;
    y = y.next;
  }
}
function value(node) { return node.val === undefined ? node.id : node.val; }
console.log(value(x) * 32 + value(y));

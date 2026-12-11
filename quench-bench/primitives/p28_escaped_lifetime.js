// OPS_PER_ITER=1000000
// Primitive: objects that escape into a global structure and die there while the program keeps running (splay's
// tree nodes and payload trees: stored in the global tree, dropped when removed). The live set stays ~1000 objects,
// so peak memory must stay at the live set's, as C's malloc/free keeps it, not grow with every allocation.
// One op = one node enqueued at the tail of a global queue of 1000 and one dequeued from its head.
function Node(value) { this.value = value; this.next = null; }
var queue = { head: null, tail: null };
function enqueue(value) {
  var node = new Node(value);
  if (queue.tail == null) queue.head = node; else queue.tail.next = node;
  queue.tail = node;
}
function dequeue() {
  var node = queue.head;
  queue.head = node.next;
  if (queue.head == null) queue.tail = null;
  return node.value;
}
for (var k = 0; k < 1000; k++) enqueue(k);
function runIter() {
  var sum = 0;
  for (var k = 0; k < 1000000; k++) {
    enqueue(k);
    sum = (sum + dequeue()) | 0;
  }
  return sum;
}
const n = +process.argv[process.argv.length - 1];
var total = 0;
for (var i = 0; i < n; i++) total = (total + runIter()) | 0;
console.log("p28_escaped_lifetime " + total);

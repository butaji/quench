// A runner of continuations: each step returns the next step, or null when done; `typeof window` is a web
// host's global, which Node leaves unbound.
function Node(value, next) { this.value = value; this.next = next; }
function run(limit) {
  var count = 0;
  var total = 0;
  function setup() { count = (count + 1) & 1023; return count < limit ? work : null; }
  function work() { total = (total + count) & 65535; return finish; }
  function finish() { return setup; }
  var continuation = setup;
  while (continuation) {
    continuation = continuation();
    if (continuation && typeof window != 'undefined') return -1;
  }
  return total;
}
const n = +process.argv[process.argv.length - 1];
let list = null;
for (let i = 0; i < n; i = (i + 1) | 0) list = new Node(i, list);
let sum = 0;
let steps = 0;
while (list) { sum = (sum + list.value) & 65535; steps = (steps + 1) & 255; list = list.next; }
console.log("continuation", run(steps), sum);

// A growing array that pop shrinks: each pop answers the last object pushed, or undefined once it is empty; an index
// a comparison bounded below its length before a pop is tested against the length at its read.
function Item(v) { this.v = v; }
function Stack() { this.items = new Array(); }
Stack.prototype.push = function (item) { this.items.push(item); };
Stack.prototype.pop = function () { return this.items.pop(); };
Stack.prototype.size = function () { return this.items.length; };
const n = +process.argv[process.argv.length - 1];
function run() {
  var stack = new Stack();
  for (var i = 0; i < n; i++) stack.push(new Item(i));
  var sum = 0, empty = 0;
  for (var i = 0; i < n + 3; i++) {
    var item = stack.pop();
    if (item == null) empty++;
    else sum += item.v * (stack.size() + 1);
  }
  var items = stack.items;
  for (var i = 0; i < 4; i++) stack.push(new Item(i * 10));
  for (var i = 0; i < items.length; i++) {
    stack.pop();
    var at = items[i];
    if (at != null) sum += at.v;
  }
  console.log(sum, empty, stack.size());
}
run();

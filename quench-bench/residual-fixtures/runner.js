// A runner that steps a continuation while it has one, else takes the next item: the item's index is bounded
// below the list's length only on the path where the continuation was null, which threading the re-test keeps.
function Item(weight) { this.weight = weight; }
function run(items) {
  var continuation = null;
  var index = 0;
  var length = items.length;
  var total = 0;
  function finish() { total = (total + 1) & 65535; return null; }
  while (continuation || index < length) {
    if (continuation) {
      continuation = continuation();
    } else {
      var item = items[index++];
      total = (total + item.weight) & 65535;
      continuation = finish;
    }
  }
  return total;
}
const n = +process.argv[process.argv.length - 1];
const items = [];
for (let i = 0; i < n; i = (i + 1) | 0) items.push(new Item(i));
console.log("runner", run(items));

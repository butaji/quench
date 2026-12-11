// Indexed stores into growing arrays: at an index a comparison bounded below the length (in place), and at a key
// that may lie past the end, which grows the array with holes that read as undefined.
function Item(v) { this.v = v; }
const n = +process.argv[process.argv.length - 1];
function run() {
  var items = new Array();
  for (var i = 0; i < n; i++) items.push(new Item(i));
  for (var i = 0; i < items.length; i++) items[i] = new Item(items[i].v * 2);
  var sparse = [];
  for (var i = 0; i < 4; i++) sparse[i * 2] = new Item(i);
  var sum = 0, holes = 0;
  for (var i = 0; i < items.length; i++) sum += items[i].v;
  for (var i = 0; i < sparse.length; i++) {
    var at = sparse[i];
    if (at == null) holes++;
    else sum += at.v;
  }
  console.log(sum, holes, sparse.length);
}
run();

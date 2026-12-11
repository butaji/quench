// A suite runner's shape: a step closure over a growing list and its index, a nested field read
// (`this.owner.weight`), and a try whose catch no protected instruction reaches.
function Owner(weight) { this.weight = weight; }
function Item(owner, value) { this.owner = owner; this.value = value; }
Item.prototype.score = function () { return (this.value * this.owner.weight) & 4095; };
function run(items) {
  var index = 0;
  var length = items.length;
  var total = 0;
  function step() {
    while (index < length) {
      var item = items[index++];
      try {
        total = (total + item.score()) & 65535;
      } catch (e) {
        total = 0;
      }
    }
  }
  step();
  return total;
}
const n = +process.argv[process.argv.length - 1];
const owner = new Owner(3);
const items = [];
for (let i = 0; i < n; i = (i + 1) | 0) items.push(new Item(owner, i));
console.log("harness", run(items), items.length);

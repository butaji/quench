var count = process.argv.length;
function increment(x) {
  return x + 1;
}
var fraction = 1.5;
function total() {
  return increment(count) + fraction;
}
var record = {};
record.first = count;
record.read = function () {
  return 20;
};
record.last = 1;
record.last = 2.5;
console.log(total(), record.first, record.read(), record.last);

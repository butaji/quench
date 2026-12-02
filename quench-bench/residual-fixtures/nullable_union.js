// Objects of several classes that may be absent: a growing array of two classes read at a key past its end is one
// of them or `undefined`, one word; its truthiness, a loose test against null and a method call read it.
function Collection() { this.items = new Array(); }
Collection.prototype.add = function (item) { this.items.push(item); };
Collection.prototype.at = function (index) { return this.items[index]; };
Collection.prototype.size = function () { return this.items.length; };
function Small(v) { this.v = v; }
Small.prototype.get = function () { return this.v; };
function Large(v) { this.v = v * 100; }
Large.prototype.get = function () { return this.v + 1; };
const n = +process.argv[process.argv.length - 1];
var c = new Collection();
for (var i = 0; i < n; i++) c.add((i & 1) ? new Small(i) : new Large(i));
function scan(c) {
  var sum = 0, present = 0, absent = 0;
  for (var i = 0; i <= c.size() + 1; i++) {
    var item = c.at(i);
    if (item) present++;
    if (item == null) absent++;
    else sum += item.get();
  }
  console.log(sum, present, absent);
}
scan(c);

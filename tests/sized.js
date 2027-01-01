function Packet(link, id) { this.link = link; this.id = id; this.a1 = 0; this.a2 = new Array(4); }
Packet.prototype.fill = function (n) { for (var i = 0; i < 4; i++) { this.a2[i] = n + i; } return this.a2[0] + this.a2[3]; };
function Queue() { this.blocks = new Array(6); this.list = null; }
Queue.prototype.add = function (id) { this.list = new Packet(this.list, id); this.blocks[id] = this.list; };
function round(k) {
  var q = new Queue(), sum = 0;
  for (var i = 0; i < 6; i++) q.add(i);
  for (var j = 0; j < 200; j++) sum += q.blocks[j % 6].fill(j + k);
  for (var p = q.list; p != null; p = p.link) sum += p.a2[1] + p.id;
  return sum;
}
var total = 0;
for (var r = 0; r < 300; r++) total += round(r);
console.log(total);
// A fraction that is a whole number is an index like that number: the array gets longer.
var half = 0.5, grown = [];
grown[half * 2] = 7; console.log(grown.length, grown[1]);
function put(t, k, v) { t[k] = v; return t.length; }
console.log(put([], half * 4, 1), put([], 0, 1), put([], half * 0, 1));
// What is pushed onto an array that stands in the source is there, and so is what is put behind a gap once the array got shorter.
var mixed = [NaN, 255, NaN, 69], text = "";
function push() { if (mixed.length < 40) mixed.push(text); }
push(); console.log(mixed.length, mixed[4] === "", mixed[mixed.length - 1] === "");
function pushed() { var l = []; l[0] = 1; l[1] = 2; for (var i = 0; i < 9; i++) l.push(i + 3); return l[2] + l[5] + l[10] + l.length; }
console.log(pushed(), pushed());
var shorter = [27, 80, 23];
function gap(n, m) { shorter.pop(); shorter.pop(); shorter[n] = 5; console.log(shorter.length, shorter[shorter.length - m], shorter[1]); }
gap(2, 1);
// An array that was given a length is longer than what was pushed onto it.
function Sized(n) { this.list = new Array(n); }
Sized.prototype.add = function (x) { this.list.push(x); return this.list.length; };
function Five() { this.list = new Array(5); }
Five.prototype.add = function (x) { this.list.push(x); return this.list.length; };
function None() { this.list = new Array(); }
None.prototype.add = function (x) { this.list.push(x); return this.list.length; };
var sized = new Sized(half * 10), five = new Five(), none = new None();
console.log(sized.add(7), sized.list[5], sized.list[0], five.add(8), five.list[5], five.list[0], none.add(9), none.list[0], none.list[5]);
// The last one goes: of none, of one, of some behind a gap, and of a list that is longer than what it holds.
None.prototype.last = function () { return this.list.pop(); };
None.prototype.set = function (i, x) { this.list[i] = x; return this.list.length; };
Sized.prototype.last = function () { return this.list.pop(); };
var some = new None();
console.log(some.last(), some.list.length, some.add(1), some.last(), some.list.length, some.last(), some.list.length);
console.log(some.add(1), some.add(2), some.set(half * 10, 6), some.last(), some.list.length, some.last(), some.list.length);
console.log(some.last(), some.last(), some.last(), some.list.length, some.add(7), some.list[1], some.list[2], some.last(), some.last(), some.last(), some.list.length);
console.log(sized.last(), sized.list.length, sized.last(), sized.list.length, sized.add(3), sized.list[4], sized.list[5]);

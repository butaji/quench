// What a function gets as `this` when it is called for no object, also where nobody can say who calls it.
var x = 7;
function plain() { return this.x; }
function Point(x) { this.x = x; }
Point.prototype.get = function() { return this.x; };
Point.prototype.by = function(f) { return f(); };
Point.prototype.sorted = function(a) { return a.sort(function(p, q) { x = this.x + 1; return p - q; }); };
var p = new Point(3), loose = p.get, all = [plain, loose, p.get];
function last(o, name) { return o[name]; }
console.log(plain(), loose(), p.get(), p.by(plain), p.by(p.get));
for (var i = 0; i < 3; i++) { var f = all[i]; console.log(f(), f.call(p), f.call(null), f.apply(undefined, []), f.call()); }
console.log(last(p, "get").call(p), last(p, "get")(), p.sorted([2, 1]).length, x > 7);
function sub(x) { Point.call(this, x); }
sub(9); new sub(4);
console.log(x, plain());
function strict() { "use strict"; return this === undefined; }
console.log(strict(), strict.call(undefined), strict.call(p));

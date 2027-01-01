// Fields that a constructor sets on each way, on one way, or only behind a call of something that isn't known: reading them gives what stands there.
var Class = { create: function () { return function () { this.initialize.apply(this, arguments); }; } };
var All = Class.create(), Some = Class.create(), Late = Class.create(), Other = Class.create();
All.prototype = { initialize: function (x, y) { this.x = x ? x : 0; this.y = y || 7; }, sum: function () { return this.x + this.y; } };
Some.prototype = { initialize: function (x) { if (x > 2) this.x = x; else if (x < 0) return; this.y = 1; }, sum: function () { return [this.x, this.y].join(); } };
function Raw(f, x) { f(this, x); this.y = 2; }
Raw.prototype.sum = function () { return [this.x, this.y].join(); };
Late.prototype = { initialize: function (x) { this.seen = typeof this.x + typeof this.y; this.x = x; this.y = x; }, sum: function () { return this.seen + this.x; } };
Other.prototype = { y: 5, initialize: function () { if (arguments.length > 1) this.y = arguments[1]; }, sum: function () { return this.y; } };
var given = [function (o, x) { o.x = x; }, function (o) { o.z = typeof o.y; }, function () {}];
function run(n) {
  var out = '';
  for (var i = 0; i < n; i++)
    out += new All(i * 0.5, i % 3).sum() + ' ' + new All(i).sum() + ' ' + new Some(i - 1).sum() + ' ' + new Raw(given[i % 3], i).sum() + ' ' +
      new Late(i).sum() + ' ' + new Other(i).sum() + ' ' + new Other(i, i).sum() + '\n';
  return out;
}
console.log(run(5));

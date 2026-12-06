var Class = {
  create: function () {
    return function () { this.initialize.apply(this, arguments); };
  }
};
var extend = function (destination, source) {
  for (var property in source) {
    destination[property] = source[property];
  }
  return destination;
};
var Base = Class.create();
Base.prototype = {
  initialize: function () { this.k = 1; },
  color: function (x) { return x + this.k; }
};
var Plain = Class.create();
Plain.prototype = extend(new Base(), {
  initialize: function (c) { this.c = c; this.k = 2; },
  color: function (x) { return x * this.c + this.k; }
});
var Lit = Class.create();
Lit.prototype = extend(new Base(), {
  initialize: function (g) { this.g = g; this.k = 3; },
  color: function (x) { return x - this.g + this.k; }
});
var n = process.argv.length > 2 ? 9 : 4;
var a = new Plain(n), b = new Lit(5);
var sum = 0;
for (var i = 0; i < 3; i++) sum += a.color(i) + b.color(i);
console.log(sum);

// A class whose prototype is an object of another class holding its own `initialize`: the new object reads
// `this.initialize` before anything stores to it, so it calls its prototype chain's.
var Base = function (a) { this.initialize(a); };
Base.prototype = { initialize: function (a) { this.size = a || 1; } };
var Solid = function (a) { this.initialize(a); };
Solid.prototype = new Base();
Solid.prototype.initialize = function (a) { this.size = a * 2; };
var scale = process.argv.length > 2 ? 5 : 4;
var sum = 0;
for (var i = 0; i < 3; i++) {
    sum += new Solid(i + scale).size + new Base(i).size;
}
console.log(sum);

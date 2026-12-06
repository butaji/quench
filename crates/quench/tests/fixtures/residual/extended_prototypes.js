var Base = function (a) { this.initialize(a); };
Base.prototype = { gloss: 2, initialize: function () {}, kind: function () { return this.gloss; } };
function extend(d, s) { d.initialize = s.initialize; return d; }
var Solid = function (a) { this.initialize(a); };
Solid.prototype = extend(new Base(), { initialize: function (g) { this.gloss = g; } });
var Chess = function (a) { this.initialize(a); };
Chess.prototype = extend(new Base(), { initialize: function (g) { this.gloss = g * 3; } });
var n = process.argv.length > 2 ? 5 : 4, sum = 0;
var all = [new Solid(n), new Chess(n)];
for (var i = 0; i < 4; i++) sum += all[i & 1].gloss;
console.log(sum);

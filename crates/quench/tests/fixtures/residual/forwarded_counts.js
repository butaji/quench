// Classes made by one maker forward their arguments to `initialize`, called with several counts.
var Class = { create: function() { return function() { this.initialize.apply(this, arguments); }; } };
var Vector = Class.create();
Vector.prototype = { initialize: function(x, y) { this.x = x || 0; this.y = y || 0; } };
var Color = Class.create();
Color.prototype = { initialize: function(r) { this.r = r || 0; } };
var scale = process.argv.length > 2 ? 3 : 2;
var sum = 0;
for (var i = 0; i < 4; i++) {
    var v = new Vector(i, scale);
    var w = new Vector();
    var c = new Color(i * scale);
    sum += v.x * v.y + w.x + w.y + c.r;
}
console.log(sum);

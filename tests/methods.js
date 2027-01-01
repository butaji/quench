function A(x){this.x = x;}
function B(x){this.x = x;}
A.prototype.f = function(){return this.x + 1;};
B.prototype.f = function(){return this.x - 1;};
function value(t) { return t.f(); }
var s = 0;
for(var i=0; i<200; i++) s+=value(i%2 ? new A(i) : new B(i));
console.log(s);
var a = new A(10), b = new A(20), old = a.f;
console.log(value(a));
a.f = B.prototype.f;
console.log(value(a), value(b));
a.f = old;
console.log(value(a));
// Shared with Lua: `this` stays out, and what is no number becomes one.
console.log(Math.sqrt(16), Math.sqrt("9"), Math.sqrt(), Math.abs(-3), Math.floor("3.5"), Math.ceil(2.1), Math.max(1, 2, 3), Math.min(4, 2), Math.pow(2, "3"), Math.round("2.5"));
console.log(String(5), String.fromCharCode(65, 66), parseInt("12", 10), parseInt("ff", 16), parseFloat("1.5"), isNaN("a"), isFinite(3));
console.log(Math.max(1, 2.5), Math.max(), Math.min(), Math.max(1, NaN, 3), Math.max("7", 2), Math.min(3, undefined), Math.min(-3, 2, -3.5));

(function () {
var n=5; var o={n, f(x){return x*this.n}, ["k"+1]:2, 3:4, 'a b':1, async:1, get:2, set:3, if:4}; console.log(o.n,o.f(2),o.k1,o[3],o['a b'],o.async,o.get,o.set,o.if);
console.log(o?.n, o?.zz?.y, o.zz?.(1), o.f?.(3), o?.["n"]); var u; console.log(u??4, 0??4, u?.a.b.c);
u ??= 6; console.log(u); u &&= 0; console.log(u); u ||= 3; console.log(u); console.log(2**10, 2**3**2); var p=3; p**=2; console.log(p);
})();
(function () {
var k="p"; var o={[k+1]:2}; console.log(o.p1);
})();
(function () {
var o={3:4, 'a b':1, if:4}; console.log(o[3],o['a b'],o.if);
})();
(function () {
var u; console.log(u??4, 0??4); var o={n:1}; console.log(o?.n,o?.zz?.y);
})();

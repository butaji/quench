// script
var k = "dy";
var o = {a: function () {}, b: () => 1, c: class {}, d: class { static name() { return 7; } }, [k]: function () {}, [k + "2"]: class {}, e: class Z {}, f: function q() {}, 1: function () {}, g: (function () {}), h: 5, ["i"]: () => 2};
var got = [o.a.name, o.b.name, o.c.name, typeof o.d.name, o.dy.name, o.dy2.name, o.e.name, o.f.name, o[1].name, o.g.name, o.h, o.i.name, Object.keys(o).join()].join(" ");
print(got === "a b c function dy dy2 Z q 1 g 5 i 1,a,b,c,d,dy,dy2,e,f,g,h,i" ? "ok" : got);

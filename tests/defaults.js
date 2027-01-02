// Only absent and undefined arguments run the initializer, from left to right.
var hits = 0;
function bind(a = ++hits, b = a + 1, c = () => a + b) {
    console.log(a, b, c(), arguments.length, hits);
}
bind(); bind(6); bind(undefined, 10); bind(null, 0); bind(false, 1); bind("", 2);
console.log(((x = 3, y = x + 1,) => x + y)());
console.log(((a = {n: 4}, b = /x/) => b.test("x") ? a.n : 0)());
function receiver() { return ((a = this.x, b = arguments[0]) => a + b)(); }
console.log(receiver.call({x: 3}, 5));

// Earlier bindings can be assigned. A closure can capture a later one.
function later(a = () => b, b = 7) { return a; }
function first(a = 1, b = (a += 2), c = a) { return [a,b,c].join(); }
console.log(later()(), first());
var x = 14;
function outside(f = () => x) { var x = 2; return f(); }
function shadow(x = 1, f = () => x) { var x = 2; return f(); }
function update(x = 1, f = () => x) { x = 2; return f(); }
console.log(outside(), shadow(), update());

// Access before initialization throws, including direct eval and writes.
function forward(x = y, y = 2) { return x; }
function dynamic(x = eval("y"), y = 2) { return x; }
function halt() { throw 42; }
try { forward(undefined, 3); } catch (e) { console.log(e.name); }
try { dynamic(); } catch (e) { console.log(e.name); }
try { ((a = a) => a)(); } catch (e) { console.log(e.name); }
try { ((a = (a = ++hits)) => a)(); } catch (e) { console.log(e.name, hits); }
try { ((a = halt(), b = ++hits) => ++hits)(); } catch (e) { console.log(e, hits); }

// Formal length stops at the first initializer, independent of the calling convention.
function sized(x, y = 3, z) {}
function many(a,b,c,d,e,f,g,h,i,j,k) { return arguments; }
console.log(sized.length, many.length, ((x=5, y)=>x).length, ((x,y,z)=>z).length);
console.log(sized.hasOwnProperty("length"));
function change(f) { "use strict"; f.length = 4; }
function keyed(f, k) { "use strict"; f[k] = 5; }
for (var i = 0; i < 1000; i++) sized.length = 2;
console.log(sized.length);
try { change(sized); } catch (e) { console.log(e.name); }
try { keyed(sized, "length"); } catch (e) { console.log(e.name); }
console.log(delete sized.length, sized.hasOwnProperty("length"));
try { change(sized); } catch (e) { console.log(e.name, sized.length); }

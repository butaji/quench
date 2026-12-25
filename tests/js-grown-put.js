// A compiled constructor adds its properties by the shape it has met. Whatever changes that afterwards must be seen.
"use strict";
let bad = 0;
const is = (got, want, name) => { if (got !== want) { bad++; console.log(name, "got", got, "want", want); } };
function add(o, a, b) { o.x = a; o.y = b; return o; }
function Point(a, b) { this.x = a; this.y = b; }
let sum = 0;
for (let i = 0; i < 60000; i++) { const p = new Point(i, 1); sum += p.x + p.y; const q = add({}, i, 2); sum += q.y; }
is(sum, 1800150000, "sum");
is(Object.keys(new Point(1, 2)).join(), "x,y", "order");
const shut = Object.preventExtensions({});
let threw = 0;
try { add(shut, 1, 2); } catch (e) { threw = e instanceof TypeError ? 1 : 2; }
is(threw, 1, "not extensible"); is("x" in shut, false, "not added");
const heir = Object.create({ set x(v) { this.z = v * 2; } });
add(heir, 4, 5); is(heir.z, 8, "setter of another prototype"); is(Object.keys(heir).join(), "z,y", "keys beside a setter");
const wide = {}; for (let i = 0; i < 40; i++) wide["k" + i] = i;
add(wide, 1, 2); is(wide.x + wide.y + wide.k39, 42, "many properties");
Object.defineProperty(Point.prototype, "x", { set(v) { this.w = v; }, configurable: true });
const late = new Point(7, 8); is(late.w, 7, "setter added later"); is(Object.keys(late).join(), "w,y", "keys after it");
delete Point.prototype.x; is(new Point(9, 1).x, 9, "setter gone again");
Object.defineProperty(Object.prototype, "y", { value: 1, writable: false, configurable: true });
threw = 0; try { new Point(1, 2); } catch (e) { threw = 1; }
is(threw, 1, "read-only on the root"); delete Object.prototype.y;
is(new Point(1, 2).y, 2, "read-only gone");
console.log(bad ? bad + " wrong" : "js-grown-put ok");

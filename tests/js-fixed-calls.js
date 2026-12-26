// script: its top variables are the global object's, as for node -e.
if (none() !== "none" || one(2) !== 3 || two(3, 4) !== "3/4" || three(1, 2, 3) !== "1,2,3") throw Error("hoisted call rows");
var out = [];
function one(a) { return a + 1; }
function none() { return "none"; }
function two(a, b) { return a + "/" + b; }
function three(a, b, c) { return [a, b, c].join(); }
function other(a) { return "other " + a; }
function self() { return typeof this; }
function count() { return arguments.length; }
function twice(a) { return "first"; }
function twice(a) { return "second"; }
function up(a) { return a < 1 ? "up" : up(a - 1); }
function swap(a) { return "old " + a; }
function late(a) { return "late " + a; }
function made(a) { }
function keep() { return function (a) { return one(a); }; }
out.push(one(1), one(), one(1, 2), none(), none(1), two(1, 2), two(1), three(1, 2, 3), three(1), self(), count(1, 2), twice(1), up(5));
function checkRows() {
  return [none(), one(7), two(3, 4), three(1, 2, 3)].join();
}
if (checkRows() !== "none,8,3/4,1,2,3") throw Error("initial call rows");
Object.defineProperty(globalThis, "two", { writable: true });
globalThis.three = () => "three";
none = () => "zero";
Object.defineProperty(globalThis, "two", { value: () => "two" });
if (checkRows() !== "zero,8,two,three") throw Error("call row replacement");
two = () => "again";
if (checkRows() !== "zero,8,again,three") throw Error("repeated replacement");
out.push(one.call(null, 4), [1, 2].map(one).join(), new made(1) instanceof made, one.length, one.name, typeof made(1));
var f = keep(); out.push(f(1)); one = other; out.push(one(2), f(2), typeof one);
out.push(swap(swap = other)); out.push(swap(3));
function byNew(a) { return "before " + a; }
function callNew() { return byNew(1); }
out.push(callNew()); one.constructor("byNew = function (a) { return 'after ' + a; }")(); out.push(callNew());
function byDefine(a) { return "before " + a; }
function callDefine() { return byDefine(1); }
out.push(callDefine()); Object.defineProperty(self.constructor("return this")(), "byDefine", { value: function (a, b) { return "defined " + a + b; } }); out.push(callDefine());
Object.defineProperty(self.constructor("return this")(), "byDefine", { writable: false }); byDefine = 3; out.push(callDefine());
function toNumber(a) { return a; }
function callNumber() { try { return toNumber(1); } catch (e) { return e instanceof TypeError; } }
out.push(callNumber()); toNumber = 5; out.push(callNumber(), toNumber);
{ function late(a) { return "block " + a; } } out.push(late(1));
function deep(n) { return n === 0 ? 0 : 1 + deep(n - 1); }
try { (function r(n) { return r(n + 1) + deep(1); })(0); } catch (e) { out.push(e instanceof RangeError); }
console.log(out.join("|") === "2|NaN|2|none|none|1/2|1/undefined|1,2,3|1,,|object|2|second|up|5|2,3|true|1|one|undefined|2|other 2|other 2|function|old function other(a) { return \"other \" + a; }|other 3|before 1|after 1|before 1|defined 1undefined|defined 1undefined|1|true|5|block 1|true" ? "js fixed calls ok" : out.join("|"));

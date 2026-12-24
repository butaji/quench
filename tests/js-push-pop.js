// push and pop: room, growth, holes, frozen arrays, inherited indices, other receivers, many arguments.
var out = [], a = [];
for (var i = 0; i < 40; i++) out.push(a.push(i));
while (a.length > 3) a.pop();
out.push(a.join(), a.push("x", "y", 7), a.pop(), a.pop(), a.length, [].pop(), [,].pop(), [1, , ].pop());
var h = [1, 2, 3]; h.length = 5; out.push(h.pop(), h.length, h.push(9), h.join("-"));
var f = Object.freeze([1, 2]);
["push", "pop"].forEach(function (m) { try { f[m](3); out.push("no"); } catch (e) { out.push(e.constructor.name); } });
var s = Object.seal([1, 2]); try { s.push(3); } catch (e) { out.push(e.constructor.name, s.length); }
var r = [1, 2]; Object.defineProperty(r, "length", { writable: false });
["push", "pop"].forEach(function (m) { try { r[m](3); out.push("no"); } catch (e) { out.push(e.constructor.name, r.length); } });
var like = { length: 2, 0: "a", 1: "b" }; out.push(Array.prototype.push.call(like, "c"), like[2], Array.prototype.pop.call(like), like.length);
var b = [1, 2, 3, 4]; b.pop(); b.pop();
Object.defineProperty(Array.prototype, 2, { set: function (v) { out.push("set" + v); }, get: function () { return "up"; }, configurable: true });
b.push(5); out.push(b.length, b[2], b.pop(), b.length); delete Array.prototype[2];
b = [1, 2]; out.push(b.push(b.push(3)), b.join()); b.push("p" + b.length + "q"); out.push(b.pop());
class My extends Array {} var m = new My(); m.push(1); m.push(2); out.push(m.pop(), m.length, m instanceof My);
console.log(out.join(" "));

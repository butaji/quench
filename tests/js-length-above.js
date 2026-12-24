// The length of an array or a String object is found from below it in the chain, at the same place again and again.
const out = []; const say = (...a) => out.push(a.map(String).join());
const len = (o) => o.length; const put = (o, v) => { "use strict"; o.length = v; return o.length; };
function Kid() {} Kid.prototype = []; const k = new Kid();
const mk = [() => k, () => Object.create([1, 2]), () => Object.create([]), () => Object.create(new String("abc")), () => Object.create(Object.create([1, 2, 3])), () => new String("four"), () => [1], () => "text", () => ({ length: 9 }), () => ({}), () => Object.create({ length: 8 }), () => Object.create(function (a, b) {}), () => new Uint8Array(6), () => Object.create(new Proxy([1, 2], {}))];
for (let i = 0; i < 4; i++) for (const m of mk) say(len(m()));
for (const m of mk) for (let i = 0; i < 300; i++) if (len(m()) !== m()["len" + "gth"]) say("wrong", m);
const up = [1, 2]; const o = Object.create(up); say(o.length); up.push(3); say(o.length); up.length = 0; say(o.length); o.length = 5; say(o.length, up.length); delete o.length; say(o.length);
for (const m of mk) { let r; try { r = put(m(), 4); } catch (e) { r = e.constructor.name; } say(r); }
class S extends String { size() { return this.length; } } class A extends Array { size() { return this.length; } } say(new S("hello").size(), A.of(1, 2, 3).size(), S.prototype.length, A.prototype.length);
console.log(out.join("\n"));

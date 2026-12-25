// JSON.parse remembers which name followed which shape. Repeated, missing, reordered, escaped and doubled names all read the same as before.
const out = [], all = t => { try { const v = JSON.parse(t); out.push(JSON.stringify(v) + " " + Object.keys(Array.isArray(v) ? v[v.length - 1] : v).join()); } catch (e) { out.push(e.name); } };
all('[{"a":1,"b":2},{"a":1,"b":2},{"b":1,"a":2},{"a":3},{"a":4,"c":5},{"a":6,"b":7,"c":8}]');
all('[{"a":1,"a":2},{"a":3,"a":4,"b":5},{"a":6,"b":7,"a":8}]'); all('[{"1":1,"a":2},{"a":1,"1":2,"0":3},{"01":1,"-1":2}]');
all('[{"a":1},{"\\u0061":2},{"a":3,"b":4},{"a":3,"\\u0062":4},{"a":3,"b\\n":4},{"a":3,"b\\n":5}]'); all('[{"b\\\\n":1},{"b\\n":2},{"b\\\\n":3}]'); all('[{"\\"":1},{"\\"":2}]');
all('[{"__proto__":1},{"__proto__":null},{"__proto__":{"x":1}}]'); all('[{"":1},{"":2,"a":3},{"":4,"a":5}]'); all('[{"é":1,"日本":2},{"é":3,"日本":4},{"é":5,"日":6}]');
all('[{"ab":1},{"a":2},{"abc":3},{"ab" : 4 },{ "ab"\n:\t5}]');
for (const bad of ['[{"a":1},{"a"1}]', '[{"a":1},{"a', '[{"a":1},{"a"', '[{"a":1},{"a":', '[{"a":1},{"a":1', '[{"a":1},{"a":1,}]', '[{"a":1},{a:1}]', '[{"a":1},{"a\n":1}]']) all(bad);
const wide = "{" + Array.from({ length: 300 }, (_, i) => `"k${i}":${i}`).join() + "}"; all("[" + wide + "," + wide + "]");
Object.prototype.a = 9; all('[{"a":1,"b":2},{"b":2}]'); delete Object.prototype.a; Object.defineProperty(Object.prototype, "b", { set() { throw 1; }, configurable: true }); all('[{"a":1,"b":2},{"a":1,"b":2}]'); delete Object.prototype.b;
const v = JSON.parse('[{"a":1,"b":2},{"a":1,"b":2}]'); v[0].c = 1; delete v[1].a; v[1].a = 5; out.push(JSON.stringify(v), JSON.stringify(Object.getOwnPropertyDescriptor(v[0], "b")));
out.push(JSON.stringify(JSON.parse('[{"a":1,"b":[2]},{"a":3,"b":[4]}]', (k, x) => typeof x === "number" ? x + 1 : k === "0" ? x : x)), JSON.stringify(JSON.parse('[{"a":1.50},{"a":2e1}]', (k, x, c) => c.source || x)));
console.log(out.join("\n"));

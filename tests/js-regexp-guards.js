// A program may replace what a match asks its prototype for, at any time and in any way; the next match must see it.
const P = RegExp.prototype, r = /a(b)?/g, out = [];
const use = () => { r.lastIndex = 0; const t = r.test("xab"); r.lastIndex = 0; return [t, "xabab".match(r)?.length, "xab".replace(r, "[$1]"), "1ab2".split(/ab/).length, /b/.test("ab"), "ab".search(/b/)].join(); };
const base = use(); console.log(base); for (let i = 0; i < 50; i++) if (use() !== base) console.log("unsteady", i);
const say = (what, f) => { let v; try { v = f(); } catch (e) { v = e.constructor.name; } console.log(what, v, "again", (() => { try { return use(); } catch (e) { return e.constructor.name; } })()); };
const swap = (o, k, d, f) => { const was = Object.getOwnPropertyDescriptor(o, k); Object.defineProperty(o, k, d); try { f(); } finally { Object.defineProperty(o, k, was); } console.log("restored", String(k), use() === base); };
let calls = 0; const exec = P.exec;
swap(P, "exec", { value: function (s) { calls++; return exec.call(this, s); }, writable: true, configurable: true }, () => { say("exec defined", use); }); console.log(calls > 0);
calls = 0; P.exec = function (s) { calls++; return exec.call(this, s); }; say("exec assigned", use); console.log(calls > 0); P.exec = exec; console.log(use() === base); calls = 0; use(); console.log(calls);
P.exec = 5; say("exec a number", use); P.exec = exec;
for (const k of ["flags", "global", "ignoreCase", "multiline", "dotAll", "unicode", "sticky", "hasIndices", "unicodeSets"]) { let asked = 0; const g = Object.getOwnPropertyDescriptor(P, k).get; swap(P, k, { get() { asked++; return g.call(this); }, configurable: true }, () => { say(k + " getter", use); }); console.log(k, asked > 0); }
swap(P, "flags", { value: "", configurable: true }, () => say("flags a value", use));
swap(RegExp, Symbol.species, { get() { return class extends RegExp { constructor(a, b) { super(a, b); calls++; } }; }, configurable: true }, () => { calls = 0; say("species", use); console.log(calls > 0); });
swap(P, "constructor", { value: { [Symbol.species]: function (a, b) { calls++; return new RegExp(a, b); } }, configurable: true, writable: true }, () => { calls = 0; say("constructor", use); console.log(calls > 0); });
P.extra = 1; console.log(use() === base); delete P.extra; console.log(use() === base);
const own = /b/; own.exec = () => null; console.log(own.test("b"), /b/.test("b")); const far = /b/; Object.setPrototypeOf(far, { __proto__: P, exec: () => null }); console.log(far.test("b"), /b/.test("b"));
delete P.exec; say("exec deleted", use); Object.defineProperty(P, "exec", { value: exec, writable: true, configurable: true }); console.log(use() === base);

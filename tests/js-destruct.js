// Patterns and for-of over plain arrays: the short way must mean what the iterator way means.
let bad = 0; const is = (n, a, b) => { a = JSON.stringify(a); b = JSON.stringify(b); if (a !== b) { bad++; console.log("FAIL " + n + ": " + a + " not " + b); } };
const hot = (n, f, want) => { let r; for (let i = 0; i < 3000; i++) r = f(i); is(n, r, want); };
hot("names", () => { const [a, b] = [1, 2]; return [a, b]; }, [1, 2]);
hot("short", () => { const [a, b, c = 3] = [1]; return [a, b === undefined, c]; }, [1, true, 3]);
hot("holes", () => { const [, a, , b] = [1, 2, 3, 4], [c = 9, d] = [, 5]; return [a, b, c, d]; }, [2, 4, 9, 5]);
hot("rest", () => { const [a, ...r] = [1, 2, , 4]; return [a, r.length, 1 in r, r]; }, [1, 3, true, [2, null, 4]]);
hot("rest none", () => { const [a, b, ...r] = [1]; return r; }, []);
hot("nested", () => { const [[a, { b }], ...[c, d]] = [[1, { b: 2 }], 3, 4]; return [a, b, c, d]; }, [1, 2, 3, 4]);
hot("text", () => { const [a, b, ...c] = "h\u{1F600}yz"; return [a, b, c]; }, ["h", "\u{1F600}", ["y", "z"]]);
hot("shrunk by a default", () => { const v = [undefined, 2, 3], [a = (v.length = 1, 7), b, c] = v; return [a, b === undefined, c === undefined]; }, [7, true, true]);
hot("grown after the end", () => { const v = [], [a = (v.push(1, 2), 7), b] = v; return [a, b === undefined]; }, [7, true]);
hot("args", () => { let log = ""; const [a, b] = new Set([1, 2]); return [a, b]; }, [1, 2]);
hot("props", (i) => { const { a, b = 5, ["c" + ""]: c, 0: z, length: n, ...r } = { a: 1, c: 3, 0: 4, length: 6, x: 7 }; return [a, b, c, z, n, r]; }, [1, 5, 3, 4, 6, { x: 7 }]);
hot("props of a text", () => { const { length, slice, nope } = "abc"; return [length, typeof slice, nope === undefined]; }, [3, "function", true]);
hot("props inherited", () => { class P { get g() { return this.v; } m() {} } const p = new P(); p.v = 8; const { g, m, v } = p; return [g, typeof m, v]; }, [8, "function", 8]);
hot("props of many shapes", (i) => { const o = i % 3 ? { q: 0, a: 1 } : { a: 1 }; if (i % 5 == 0) o["k" + i % 7] = 1; const { a, no } = o; return [a, no === undefined]; }, [1, true]);
hot("assign", () => { let a, b, o = {}; [a, o.x] = [1, 2]; ({ a: o.y, b = 4 } = { a: 3 }); [a, b] = [b, a]; return [a, b, o]; }, [4, 1, { x: 2, y: 3 }]);
for (const v of [null, undefined]) { try { const { a } = v; bad++; } catch (e) { is("nullish", e instanceof TypeError, true); } }
const kinds = [undefined, null, 1, "s", true, {}, [], () => 1, Symbol(), 1n, class {}, new Proxy(() => 1, {}), new Proxy({}, {})];
const words = ["undefined", "object", "number", "string", "boolean", "object", "object", "function", "symbol", "bigint", "function", "function", "object"];
hot("typeof", () => kinds.map((v, i) => typeof v === words[i] && typeof v == words[i] && !(typeof v !== words[i])
  && [typeof v === "undefined", typeof v === "object", typeof v === "number", typeof v === "string", typeof v === "boolean", typeof v === "function", typeof v === "symbol", typeof v === "bigint", typeof v === "other"].filter((x) => x).length == 1).every((x) => x), true);
const sum = (v) => { let n = 0; for (const x of v) n = n * 3 + x; return n; };
hot("for-of", () => sum([1, 2, 3]), 18);
hot("for-of grown", () => { const v = [1, 2]; let n = 0; for (const x of v) { n += x; if (v.length < 5) v.push(x); } return n; }, 7);
hot("absent", (i) => { const o = { a: 1 }; return [o.zz === undefined, o.toString === Object.prototype.toString]; }, [true, true]);
{ const o = { a: 1 }, read = () => o.later; for (let i = 0; i < 3000; i++) read(); Object.prototype.later = 5; is("absent, then there", read(), 5); delete Object.prototype.later; is("gone again", read() === undefined, true); }
Object.prototype.extra = 1; is("after a new word on Object.prototype", [sum([1, 2, 3]), (([a, b]) => a + b)([1, 2])], [18, 3]); delete Object.prototype.extra;
let shut = 0; Object.prototype.return = function () { shut++; return {}; };
is("return on Object.prototype", [(([a]) => a)([1, 2]), shut], [1, 1]);
for (const x of [1, 2]) break; is("break calls it", shut, 2); delete Object.prototype.return;
is("without it", [(([a]) => a)([1, 2]), shut], [1, 2]);
const AI = Object.getPrototypeOf([][Symbol.iterator]()), next = AI.next; let steps = 0;
AI.next = function () { steps++; return next.call(this); }; is("own next", [sum([1, 2]), (([a, b]) => b)([1, 2]), steps], [5, 2, 5]); AI.next = next;
const own = [1, 2]; own[Symbol.iterator] = function* () { yield 7; }; is("own iterator", [sum(own), (([a, b]) => [a, b === undefined])(own)], [7, [7, true]]);
const real = Array.prototype[Symbol.iterator]; Array.prototype[Symbol.iterator] = function* () { yield 9; }; const patched = [sum([1, 2]), (([a]) => a)([1])]; Array.prototype[Symbol.iterator] = real; is("patched", patched, [9, 9]); is("put back", sum([1, 2]), 5);
(async () => { let n = 0; for (let k = 0; k < 500; k++) for await (const x of [1, Promise.resolve(2)]) n += x; is("for await", n, 1500);
  const later = async (v) => { let r = []; for (const x of v) r.push(await x); return r; }; let r; for (let i = 0; i < 300; i++) r = await later([1, Promise.resolve(2), 3]); is("await inside for-of", r, [1, 2, 3]);
  const g = function* (v) { for (const x of v) yield x * 2; }; for (let i = 0; i < 300; i++) r = [...g([1, 2])]; is("yield inside for-of", r, [2, 4]);
// Texts compared from their last word: every length and every place of a difference.
for (let n = 1; n < 40; n++) {
  const a = "x".repeat(n), same = (a + "y").slice(0, n);
  if (a !== same) throw new Error("equal texts of length " + n);
  for (let i = 0; i < n; i++) if (a === a.slice(0, i) + "z" + a.slice(i + 1)) throw new Error("texts of length " + n + " differ at " + i);
}
{
  const said = [];
  const t = (f) => { try { said.push(f()); } catch (e) { said.push(e.name); } };
  t(() => { let a = 1, b = a + 1; return b; });
  t(() => { let a = b, b = 1; return a; });
  t(() => { let a = a, b = 1; return b; });
  t(() => { let f = () => c, c = 3; return f(); });
  t(() => { let f = () => c, g = f(), c = 3; return g; });
  t(() => { const { x, y = x } = { x: 4 }, z = x + y; return z; });
  t(() => { const a = 1, b = (() => { a = 2; })(); return b; });
  t(() => { switch (1) { case 0: let q = 1, w = q; case 1: return w; } });
  t(() => { let a = 1, b = eval("a + 1"); return b; });
  t(() => { let s = 0; for (let i = 0, n = i + 3; i < n; i++) s += i; return s; });
  const got = said.join("|"), want = "2|ReferenceError|ReferenceError|3|ReferenceError|8|TypeError|ReferenceError|2|3";
  if (got !== want) throw new Error("one declaration, several names: " + got);
}
  console.log(bad ? "destruct " + bad + " wrong" : "destruct ok"); if (bad) throw new Error("wrong"); })();

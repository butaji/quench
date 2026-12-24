// Iterator results and the protocol methods of strings are found at remembered places: a later change is seen.
const out = [];
const say = (...a) => out.push(a.map(String).join(" "));
const over = (make) => ({ [Symbol.iterator]: () => { let i = 0; return { next: () => make(i++) }; } });
const kinds = [
  (i) => ({ done: i > 2, value: i }),
  (i) => ({ value: i * 10, done: i > 1 }),
  (i) => (i > 1 ? { done: true } : { value: i }),
  (i) => ({ get done() { return i > 1; }, get value() { return "g" + i; } }),
  (i) => Object.create({ done: i > 1, value: "up" + i }),
  (i) => new Proxy({ done: i > 1, value: "p" + i }, {}),
  (i) => Object.assign(() => 0, { done: i > 1, value: "f" + i }),
];
for (let round = 0; round < 3; round++)
  for (const k of kinds) { const got = []; for (const v of over(k)) got.push(v); say(got, [...over(k)], Array.from(over(k))); }
Object.prototype.done = true;
say([...over((i) => ({ value: i }))].length);
delete Object.prototype.done;
let bad = 0;
for (const r of [1, null, undefined, "x"]) try { for (const v of over(() => r)) bad += 100; } catch (e) { bad += e instanceof TypeError ? 1 : 50; }
say(bad);
let closed = 0;
class It { next() { return { done: false, value: 1 }; } [Symbol.iterator]() { return this; } }
for (const v of new It()) break;
It.prototype.return = function () { closed++; return {}; };
for (const v of new It()) break;
const own = new It(); own.return = () => { closed += 10; return {}; };
for (const v of own) break;
delete It.prototype.return;
for (const v of new It()) break;
say(closed);
function* outer(x) { return yield* x; }
const thrower = { [Symbol.iterator]() { return this; }, next: () => ({ done: false, value: 1 }), throw: (e) => ({ done: true, value: "t" + e }), return: (v) => ({ done: true, value: "r" + v }) };
let g = outer(thrower); g.next(); say(JSON.stringify(g.throw(5)));
g = outer(thrower); g.next(); say(JSON.stringify(g.return(6)));
const text = () => ["abcabc".replace(/b/, "x"), "abcabc".split(/b/), "abcabc".match(/b/).index, "abcabc".search(/c/), [..."abcabc".matchAll(/b/g)].length, "a.b".split("."), "a.b".replace(".", "-")].join("|");
for (let i = 0; i < 3; i++) say(text());
const mine = { [Symbol.replace]: (s, r) => "R" + s + r, [Symbol.split]: (s) => ["S", s], [Symbol.match]: (s) => "M" + s, [Symbol.search]: (s) => "F" + s, [Symbol.matchAll]: (s) => "A" + s };
for (let i = 0; i < 2; i++) say("q".replace(mine, 1), "q".split(mine), "q".match(mine), "q".search(mine), "q".matchAll({ ...mine, [Symbol.match]: undefined }), text());
const re = /b/; re[Symbol.replace] = () => "own"; say("abc".replace(re, "x"), "abc".replace(/b/, "x"));
for (const s of ["replace", "split", "match", "search"]) {
  const old = RegExp.prototype[Symbol[s]];
  Object.defineProperty(RegExp.prototype, Symbol[s], { value: () => "patched " + s, configurable: true, writable: true });
  say("abc"[s](/b/, "x"), "abc"[s === "match" || s === "search" ? s : "at"]("b"));
  Object.defineProperty(RegExp.prototype, Symbol[s], { value: old, configurable: true, writable: true });
  say(text());
}
const plain = /b/; plain[Symbol.match] = false; say("a/b/c".includes(plain), "/b/x".startsWith(plain));
try { "abc".includes(/b/); } catch (e) { say(e.constructor.name); }
try { "abc".replace({ [Symbol.replace]: 1 }, ""); } catch (e) { say(e.constructor.name); }
(async () => {
  const later = (make) => ({ [Symbol.asyncIterator]: () => { let i = 0; return { next: async () => make(i++) }; } });
  for (const k of kinds.slice(0, 5)) { const got = []; for await (const v of later(k)) got.push(v); for await (const v of over(k)) got.push(v); say(got); }
  console.log(out.join("\n"));
})();

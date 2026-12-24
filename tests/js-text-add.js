// Adding text to every kind of value, and charCodeAt and length on every kind of text and index.
const assert = (ok, what) => { if (!ok) throw new Error(what); };
const same = (a, b, what) => assert(Object.is(a, b), what + ": " + String(a) + " is not " + String(b));
const add = (a, b) => a + b;
const long = "x".repeat(600), joined = long + long;
const rows = [["a", "b", "ab"], ["a", 1, "a1"], [1, "a", "1a"], ["a", -7, "a-7"], ["a", 1.5, "a1.5"], [-0, "a", "0a"], ["a", 2 ** 47, "a140737488355328"],
  ["a", true, "atrue"], [false, "a", "falsea"], ["#t", 1, "#t1"], ["a", null, "anull"], ["a", undefined, "aundefined"], ["a", 5n, "a5"], ["a", [1, 2], "a1,2"],
  [{ toString() { return "o"; } }, "a", "oa"], ["a", { valueOf() { return 3; } }, "a3"], ["", 0, "0"], ["\ud83d", "\ude00", "😀"], [1, 2, 3], [true, 1, 2], [2n, 3n, 5n]];
for (let turn = 0; turn < 300; turn++) for (const [a, b, want] of rows) same(add(a, b), want, "sum");
same(add(joined, 1).length, 1201, "joined and a number"); same(add(1, joined)[0], "1", "a number and joined");
for (const f of [() => "a" + Symbol("s"), () => 1n + 1, () => String.prototype.charCodeAt.call(null, 0)]) {
  let threw = false; try { f(); } catch (e) { threw = e instanceof TypeError; } assert(threw, "throws");
}
const at = (s, i) => s.charCodeAt(i);
for (let turn = 0; turn < 300; turn++) {
  same(at("abc", 1), 98, "ascii"); same(at("abc", 3), NaN, "past the end"); same(at("abc", -1), NaN, "before the start"); same(at("", 0), NaN, "empty");
  same(at("aé😀", 1), 233, "two bytes"); same(at("aé😀", 2), 0xd83d, "high half"); same(at("aé😀", 3), 0xde00, "low half"); same(at("aé😀", 4), NaN, "past the units");
  same(at("abc", "1"), 98, "text index"); same(at("abc", 1.9), 98, "fraction"); same(at("abc"), 97, "no index"); same(at("abc", NaN), 97, "nan"); same(at("abc", Infinity), NaN, "infinity");
  same(at(joined, 1199), 120, "joined"); same(at(new String("abc"), 2), 99, "wrapped"); same("aé😀".length, 4, "units"); same(joined.length, 1200, "joined length"); same("".length, 0, "no length");
}
same(String.prototype.charCodeAt.call(123, 1), 50, "a number's text");
console.log("ok");

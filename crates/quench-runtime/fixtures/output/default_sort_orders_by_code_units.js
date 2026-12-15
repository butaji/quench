// Without a comparator, values follow their strings' UTF-16 code units (an astral pair's
// lead surrogate before U+FF5E, a lone surrogate by its unit), `undefined` and holes go last,
// an object's `toString` runs at comparisons, and a Symbol throws only once compared.
let calls = 0; const obj = (s) => ({ toString() { calls++; return s; } });
print(JSON.stringify(["\u{1F600}", "\uFF5E", "a", 10, 9, 1, null, true, false, -0, NaN, 1e21, "B", "", "ab", "\ud800", "\udfff", "\uffff", 3n, -2n].sort(), (k, v) => typeof v === "bigint" ? v + "n" : v));
const holes = [3, 20, 100, undefined, , 5, , null];
holes.sort();
print(holes.length + ":" + Object.keys(holes).join(",") + ":" + holes.map((v) => v === undefined ? "u" : String(v)).join("|"));
const objects = [obj("b"), obj("a"), obj("c"), "bb", 1];
print(objects.sort().join(",") + ":" + (calls >= 2 * (objects.length - 1)));
for (const values of [[Symbol("x"), 1], [1, Symbol("x")], [Symbol(), Symbol()]]) {
  try { values.sort(); print("no throw"); } catch (e) { print(e.constructor.name); }
}
print([Symbol.iterator].sort().length + ":" + [].sort().length + ":" + [undefined, Symbol()].sort().length);
const source = ["b", "a", 10, 9];
print(source.toSorted().join() + ":" + source.join() + ":" + [, "b", undefined, "a"].toSorted().map(String).join());
print([3n, 20n, 100n, -1n].sort().join() + ":" + [2, 1, 10].sort().join());
// expect: ["","-2n",0,1,10,1e+21,"3n",9,"B",null,"a","ab",false,null,true,"\ud800","😀","\udfff","～","￿"]
// expect: 8:0,1,2,3,4,5:100|20|3|5|null|u||
// expect: 1,a,b,bb,c:true
// expect: TypeError
// expect: TypeError
// expect: TypeError
// expect: 1:0:2
// expect: 10,9,a,b:b,a,10,9:a,b,undefined,undefined
// expect: -1,100,20,3:1,10,2

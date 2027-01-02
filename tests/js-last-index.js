var s = "abcabcé中abc", wide = "中ab中ab";
for (var t of [s, wide, "aaa", ""]) for (var p of ["abc", "a", "", "中", "中ab", "zz", "aaaa"]) {
  var out = [t.lastIndexOf(p)];
  for (var at of [undefined, null, 0, 1, 2, 5, 7, 100, -1, NaN, Infinity, -Infinity, "3", 2.9]) out.push(t.lastIndexOf(p, at));
  console.log(out.join(" "));
}
console.log("null undefined".lastIndexOf(), "x".lastIndexOf.length);

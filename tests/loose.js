var v = [0, 1, -1, 1.5, NaN, "", " ", "0", "1", "1.5", "a", "NaN", true, false, null, undefined, [], [1], [1, 2], ["a"], {}, [[1]], [null], Math.floor, "[object Object]", "1,2"];
function loose(a, b) { return a == b; }
function unlike(a, b) { return a != b; }
function strict(a, b) { return a === b; }
function not(a, b) { return a !== b; }
function table(f) { var out = []; for (var i = 0; i < v.length; i++) { var s = ""; for (var j = 0; j < v.length; j++) s += f(v[i], v[j]) ? "1" : "0"; out.push(s); } return out.join("\n"); }
for (var round = 0; round < 300; round++) { table(loose); table(unlike); }
console.log(table(loose)); console.log(table(unlike)); 
console.log(1 == "1", "1" == 1, true == 1, "" == 0, "b" == "b", null == 0, 0 == null, null == undefined, [1] == 1, ({}) == "[object Object]", 2 != "2", "x" != 3, true != "1");
function count(l, x) { var n = 0; for (var i = 0; i < l.length; i++) { if (l[i] == x) n++; if (l[i] != x) n += 100; } return n; }
console.log(count([1, 2, "1", true], 1), count(["1", "2"], 1), count([1, 2], "2"), count([1.5, 2], "1.5"), count(v, 0), count(v, "1"));
var w = [0, 1, -1, 1.5, NaN, "", "0", "10", "9", "a", true, false, undefined, 1e21];
function less(a, b) { return a < b; }
function most(a, b) { return a <= b; }
function ordered(f) { var out = []; for (var i = 0; i < w.length; i++) { var s = ""; for (var j = 0; j < w.length; j++) s += f(w[i], w[j]) ? "1" : "0"; out.push(s); } return out.join("\n"); }
for (round = 0; round < 300; round++) { ordered(less); ordered(most); }
console.log(ordered(less)); console.log(ordered(most));
console.log("123456789012345678" * 1, "0x7fffffffffffffff" - 0, "140737488355328" | 0, -"140737488355329", "1e3" > 999, "abc" >= "abd", 140737488355327 < "140737488355328");

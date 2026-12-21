// => FTFTFFTF true false true\nfallback five 0 7 big
var vals = [0, 1, "", "a", null, undefined, true, false], s = "";
for (var i = 0; i < vals.length; i++) { if (vals[i]) s = s + "T"; else s = s + "F"; } print(s, !0, !"x", !!"yes");
print(0 || "fallback", 5 && "five", 0 && "no", null || 0 || 7, 4 > 3 ? "big" : "small");

const out = [];
const a = [1, "a", NaN, undefined, null, -0, 10n, , "b"];
for (const s of [1, "a", NaN, undefined, 0, 10n, "b", "z"]) out.push([a.includes(s), a.indexOf(s), a.lastIndexOf(s), a.includes(s, 6)].join());
Array.prototype[7] = "p";
out.push(a.includes("p"), a.indexOf("p"), a.lastIndexOf("p"));
delete Array.prototype[7];
const shrink = [1, 2, 3, 4];
out.push(shrink.indexOf(4, { valueOf() { shrink.length = 2; return 0; } }));
const getter = [1, 2, 3]; Object.defineProperty(getter, 1, { get() { getter.length = 1; return 2; } });
out.push(getter.includes(3), getter.indexOf(3));
out.push([1, "a", null, undefined, true, -0, 1.5, , "é"].join("-"));
const log = []; const o = { toString() { log.push("o"); return "O"; } };
out.push([1, o, 3].join(","), log.join());
print(out.join(" | "));
// expect: true,0,0,false | true,1,1,false | true,-1,-1,false | true,3,3,true | true,5,5,false | true,6,6,true | true,8,8,true | false,-1,-1,false | true | 7 | 7 | -1 | false | -1 | 1-a---true-0-1.5--é | 1,O,3 | o

// indexOf and includes look for an integer, an object or a text in one loop each; every other value is compared as === does.
const o = {}, p = {}, f = () => 1, sy = Symbol("s"), big = 12345678901234567890n;
let rope = ""; for (let i = 0; i < 40; i++) rope += "ab" + (i % 3);
let same = ""; for (let i = 0; i < 40; i++) same = same + ("ab" + (i % 3));
const mixed = [0, -0, 1, "1", 1.5, NaN, null, undefined, true, false, "true", "", o, p, f, sy, big, 2n, rope, "é", "\ud83d\ude00", 2 ** 47, 2 ** 53, -1, [1], "last"];
const sought = [0, -0, 1, "1", 1.5, NaN, null, undefined, true, false, "true", "false", "", o, p, {}, f, () => 1, sy, Symbol("s"), 12345678901234567890n, 2n, 2, same, same + "x", rope, "é", "\u00e9", "\ud83d\ude00", "\ud83d", 2 ** 47, 2 ** 53, -1, mixed[24], [1], "last", "la" + "st"];
for (const x of sought) console.log(typeof x, mixed.indexOf(x), mixed.includes(x), mixed.lastIndexOf(x), mixed.indexOf(x, 13), mixed.indexOf(x, -3), mixed.includes(x, 40));
const holes = [, 1, , "a", , o]; holes.length = 9;
for (const x of [undefined, 1, "a", o, null]) console.log(holes.indexOf(x), holes.includes(x), holes.lastIndexOf(x));
Array.prototype[2] = "a"; Array.prototype[4] = o;
for (const x of [undefined, 1, "a", o]) console.log(holes.indexOf(x), holes.includes(x));
delete Array.prototype[2]; delete Array.prototype[4];
const like = { length: 4, 0: "x", 2: o, 3: 7 };
for (const x of ["x", o, 7, undefined]) console.log(Array.prototype.indexOf.call(like, x), Array.prototype.includes.call(like, x));
const shrinks = [1, 2, 3, o]; console.log(shrinks.indexOf(o, { valueOf() { shrinks.length = 2; return 0; } }), shrinks.includes(undefined, { valueOf() { shrinks.length = 1; return 0; } }));
class Sub extends Array {} const sub = Sub.from(["q", o, 5]); console.log(sub.indexOf(o), sub.indexOf("q"), sub.indexOf(5), sub.includes("z"), [].indexOf(o), [o].indexOf(o, 1));

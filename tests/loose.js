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
// ++ and -- count, also from a text. Whole numbers beyond 2^47 are numbers like others, and -0 stays what it is.
var five = "5", o = {x: "3"}, seven = "7", none = ""; five++; o.x++; ++o.x; seven--; none++; var was = "5";
console.log(five, o.x, seven, none, was++ + 1, was);
console.log((140737488355327 + 30) - 4, 38 + (140737488355327 + 30), Math.floor(9007199254740991) / 0, Math.abs(-9007199254740991) / 2);
console.log(1 / Math.floor(-0), 1 / Math.ceil(-0.5), 1 / Math.floor(0.5), Math.floor("3.7"), Math.floor(-0.5), Math.ceil(1e300));
function inspect(x) {
  console.log(x, typeof x, typeof x === "object", typeof x === "boolean", !x, x == null, x === null, x == undefined, x === undefined, x == 0, x == false, String(x), +x);
}
inspect(null);
inspect(undefined);
inspect(false);
inspect(0);
inspect("");
console.log([null, undefined, false].join("/"), /x/.exec("") === null, "a".match(/b/g) === null);
function receiver(){return this===globalThis;}
console.log(receiver.call(null));
function strict(){'use strict';return this===null;}
console.log(strict.call(null));
// One of several ways gives the value: no way's copy stands for all.
function oneOf(a, b, i) { return [(i ? a : b) * 0.5, (i ? a : b) + a, (a || b) * 2, (a && b) * 2].join(); }
console.log(oneOf(1, 2, 3), oneOf(1, 2, 0), oneOf(0, 4, 1));
// A field that is undefined or null, and nothing else, or an object beside them.
function Held() { this.count = 0; }
Held.prototype = {
    base: null,
    clear: function () { this.base = null; },
    put: function (v) { this.base = v; },
    say: function () { return [this.base ? "some" : "none", this.base == null, this.base === null, this.base === undefined, typeof this.base].join(); },
    read: function () { try { return this.base.count; } catch (e) { return "thrown"; } }
};
var bare = new Held(), full = new Held();
console.log(bare.say(), bare.read()); bare.clear(); console.log(bare.say(), bare.read());
console.log(full.say(), full.read()); full.put(bare); console.log(full.say(), full.read()); full.clear(); console.log(full.say(), full.read());
// A number's truth: neither nought nor NaN.
function truth(x) { var r = x * 1.5; return (r ? "t" : "f") + (!r ? "n" : "y") + (r ? r : 0); }
console.log(truth(1), truth(0), truth(-0), truth(NaN), truth(1e-320), truth(-1), truth(1 / 0));
// Nobody asks for the texts of these arrays by name, only their sum does.
(function () {
var out;function table(){out=[7,8]}for(var r=0;r<20;r++){table()}console.log([1,2,3]+"",{}+"",[["a"],[]]+"",String([,1]))
})();
(function () {
var out;function table(){out=[];out.join()}for(var r=0;r<20;r++){table()}var q=[1];console.log(q+"",q.length,q[0],[{}]+"");
})();
(function () {
function A(){this.x=1} A.prototype.toString=function(){return "A"+this.x};var out;function table(){out=[7,8]}for(var r=0;r<20;r++){table()}console.log([new A]+"",new A+"",{toString(){return [5,6]+""}}+"")
})();

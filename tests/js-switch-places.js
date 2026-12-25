// Cases that share a place in a switch's table, values that no case has, and cases that a declaration changes.
const names = []; for (let i = 0; i < 40; i++) names.push("n" + i * 7);
const body = names.map((n, i) => `case ${JSON.stringify(n)}: return ${i};`).join("");
const f = new Function("x", `switch (x) {${body} default: return -1}`);
let sum = 0;
for (let k = 0; k < 50; k++) for (let i = 0; i < 300; i++) sum += f("n" + i) * (i + 1);
console.log(sum, f("n0"), f("n273"), f("n274"), f(0), f(null), f(undefined), f(NaN), f({ toString() { return "n0"; } }), f(Symbol("n0")));
function g(x) { switch (x) { case 1: return "one"; case "1": return "text"; case 17: return "17"; case 33: return "33"; case -1: return "minus"; case 1.5: return "half"; } return "none"; }
for (let k = 0; k < 3; k++) console.log([1, "1", 17, 33, -1, 1.5, 49, -0, 0, 1.0, true, 4294967297, 1n].map(g).join());
const A = Symbol("a"), B = Symbol("a"), C = Symbol(), D = Symbol.iterator;
function h(x) { switch (x) { case A: return "A"; case B: return "B"; case C: return "C"; case D: return "D"; case "a": return "a"; } return "-"; }
for (let k = 0; k < 3; k++) console.log([A, B, C, D, "a", Symbol("a"), Symbol.for("a")].map(h).join());
const kept = []; for (let i = 0; i < 20000; i++) { kept.push(Symbol("s" + i)); if (h(kept[i]) !== "-") console.log("wrong", i); }
console.log([A, B, C, D].map(h).join());

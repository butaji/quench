// A text that is too deep for the parser's stack gives an error that can be caught, and the program goes on.
const deep = (n) => "(".repeat(n) + "1" + ")".repeat(n);
if (eval(deep(500)) !== 1) throw new Error("500 levels");
for (const n of [100000, 200000]) {
  let said = "";
  try { eval(deep(n)); } catch (e) { said = e.name; }
  if (said !== "RangeError") throw new Error(`${n} levels: ${said}`);
}
// A long function is no deep one: each of its statements stands beside the others.
let long = "(function () { let s = 0;\n";
for (let i = 0; i < 100000; i++) long += "s += 1;\n";
if (eval(long + "return s; })()") !== 100000) throw new Error("a long function");
console.log("js text too deep ok");

// Strings pushed onto a growing array (a text, a concatenation with a number, an error's text), then joined
// with a separator and with the default comma (`Emitter::push`, `Emitter::join`).
const n = +process.argv[process.argv.length - 1];
const lines = [];
function report(name, value) { lines.push(name + ": " + value); }
function fail(name, error) { lines.push("ERR " + name + " " + error); }
let sum = 0;
for (let i = 0; i < n; i = (i + 1) | 0) sum = (sum + i) | 0;
report("sum", sum);
lines.push("half: " + sum / 4);
lines.push("plain");
try { null.x; } catch (e) { fail("null", e); }
console.log(lines.join("\n"));
console.log(lines.join());

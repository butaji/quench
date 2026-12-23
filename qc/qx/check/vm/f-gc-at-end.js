// A stack overflow that lands inside a collection: every call allocates, and each round begins at another depth, so some collection starts at the very end of the stack.
const kept = [], rounds = 3;
for (let i = 0; i < 100000; i++) { const o = { a: i, b: i, c: i }; if (i % 4 === 0) kept.push(o); }
let text = "";
function lists() { arguments; lists(1); }
function begin(n) { const x = [n]; return n === 0 ? lists() : -begin(x[0] - 1); }
for (let i = 0; i < rounds; i++) try { begin(i); } catch (e) { text += e instanceof RangeError ? "round " + (i + 0.5) : e; }
print(text === "round 0.5round 1.5round 2.5" ? "ok" : "bad " + text);

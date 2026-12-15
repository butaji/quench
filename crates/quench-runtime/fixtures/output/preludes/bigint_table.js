const ops = { "+": (a, b) => a + b, "-": (a, b) => a - b, "*": (a, b) => a * b, "/": (a, b) => a / b, "%": (a, b) => a % b };
const run = (op, a, b) => { try { return String(ops[op](a, b)); } catch (e) { return e.constructor.name; } };
const table = (pairs, names) => { for (const [a, b] of pairs) print(a + " " + b + " " + names.map((op) => run(op, a, b)).join(" ")); };
const m63 = 2n ** 63n, m64 = 2n ** 64n;

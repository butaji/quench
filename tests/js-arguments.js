// The arguments object: its keys, their order and flags stay the same however it is stored.
const say = (...xs) => out.push(xs.map((x) => typeof x === "string" ? x : JSON.stringify(x)).join(" "));
const out = [];
function sloppy(a, b) { a = 9; arguments[1] = 8; say(arguments[0], b, Reflect.ownKeys(arguments).map(String), arguments.length, arguments.callee === sloppy); return arguments; }
function strict(a) { "use strict"; a = 9; say(arguments[0], arguments[1] === undefined, Object.keys(arguments), Object.getOwnPropertyDescriptor(arguments, "0"), Object.getOwnPropertyDescriptor(arguments, "length")); return arguments; }
function all() { return arguments; }
sloppy(1, 2, 3);
sloppy();
strict(1);
strict();
const x = all(1, 2, 3, 4);
delete x[1]; x[7] = "seven"; x.name = "n"; x[1] = "one";
say(Reflect.ownKeys(x).map(String), [...x], x.length, 1 in x, 5 in x, -1 in x);
const y = all("a", "b");
Object.defineProperty(y, 0, { enumerable: false }); y.length = 1;
say(Object.keys(y), [...y], Object.getOwnPropertyDescriptor(y, 0));
const z = Object.freeze(all(1, 2));
try { (function () { "use strict"; z[0] = 5; })(); } catch (e) { say(e.name); }
say(z[0], Object.isFrozen(z), Object.prototype.toString.call(z), Array.prototype.slice.call(z, 1));
const many = all(...Array.from({ length: 40 }, (_, i) => i));
say(many[39], many.length, Object.keys(many).length, Math.max.apply(null, many));
let sum = 0;
for (const k in all(5, 6)) sum += k + ";";
say(sum);
function add() { let s = 0; for (let i = 0; i < arguments.length; i++) s += arguments[i]; return s; }
let total = 0;
for (let i = 0; i < 20000; i++) total += add(i, 1, 2, 3);
say(total);
try { strict(1).callee; } catch (e) { say(e.name); }
say(Object.getOwnPropertyDescriptor(strict(), "callee").get === Object.getOwnPropertyDescriptor(strict(1, 2), "callee").set);
const o = { 0: "zero", a: 1 }; say(o[0], o[1] === undefined, ({ a: 1, b: 2 })[0] === undefined, ({ a: 1, b: 2 })[1] === undefined);
const want = 1000000007; let h = 7;
for (const c of out.join("\n")) h = (h * 31 + c.charCodeAt(0)) % want;
if (h !== 927955695) throw new Error("the arguments object changed:\n" + out.join("\n"));
console.log("js arguments ok");

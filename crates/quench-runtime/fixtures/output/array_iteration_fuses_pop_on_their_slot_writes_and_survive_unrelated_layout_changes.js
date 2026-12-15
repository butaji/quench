const out = [];
const spread = (xs) => [...xs].join("");
const forOf = (xs) => { let s = ""; for (const x of xs) s += x; return s; };
for (let i = 0; i < 200; i++) { spread([1, 2]); forOf([1, 2]); }
Array.prototype.extra = function () {}; Object.defineProperty(Array.prototype, "other", { value: 1, configurable: true });
out.push(spread([1, 2]), forOf([3, 4]));
const proto = Object.getPrototypeOf([][Symbol.iterator]()); const next = proto.next;
let steps = 0; proto.next = function () { steps++; return next.call(this); };
out.push(spread([5, 6]), forOf([7]), steps); proto.next = next;
const values = Array.prototype[Symbol.iterator];
Array.prototype[Symbol.iterator] = function* () { yield "own"; };
const [first] = [8, 9]; out.push(spread([1, 2]), forOf([3]), first, Math.max(...[1, 2]));
Array.prototype[Symbol.iterator] = values; out.push(spread([1, 2]), forOf([3, 4]));
delete Array.prototype[Symbol.iterator];
try { spread([1]); out.push("no error"); } catch (e) { out.push(e.constructor.name); }
Array.prototype[Symbol.iterator] = values; out.push(spread([4, 5]));
print(out.join(" "));
// expect: 12 34 56 7 5 own own own NaN 12 34 TypeError 45

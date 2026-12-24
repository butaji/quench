function check(a, b, expected) {
  if ((a == b) !== expected || (b == a) !== expected ||
      (a != b) === expected || (b != a) === expected) {
    throw new Error("incorrect loose equality");
  }
}
check(7, 7, true);
check(7, 8, false);
check(0, -0, true);
check(1, 1.5, false);
check(1.5, 1.5, true);
check(NaN, NaN, false);
check(NaN, 0, false);
check(Infinity, Infinity, true);
check(1, true, true);
check(0, null, false);
check(0, undefined, false);
check(7, "7", true);
check(1.5, "1.5", true);
check(7, 7n, true);
check(7.5, 7n, false);

let calls = 0;
const box = {valueOf() { calls++; return 7; }};
check(7, box, true);
check(7.5, box, false);
check(box, box, true);
check(box, {}, false);
// Both operands come from the caller. Strict equality must never coerce the box.
function strictPair(a, b) {
  const expected = Number.isNaN(a) ? false :
    Object.is(a, b) || (Object.is(a, 0) && Object.is(b, -0)) ||
    (Object.is(a, -0) && Object.is(b, 0));
  if ((a === b) !== expected || (a !== b) === expected)
    throw Error("incorrect dynamic strict comparison");
}
const values = [0, -0, 7, 7.5, NaN, Infinity, true, false, null, undefined, "7", 7n, box, {}];
for (const a of values) for (const b of values) strictPair(a, b);
// The numeric strict path must never coerce the other operand.
function zero(x) { return x === 0; }
for (const x of [-0, 0, false, null, undefined, "0", 0n, NaN, box]) {
  const expected = Object.is(x, 0) || Object.is(x, -0);
  if (zero(x) !== expected || (0 === x) !== expected)
    throw new Error("incorrect strict zero comparison");
}
if (box === 7 || 7 === box || 1.5 !== 1.5 || NaN === NaN)
  throw new Error("incorrect strict number comparison");
if (calls !== 8) throw new Error("wrong number of coercions");
// Both conversion paths must pass the original receiver through proxy traps.
const order = [];
const target = {
  [Symbol.toPrimitive](hint) {
    if (this !== proxy || hint !== "default") throw Error("wrong primitive hint or receiver");
    return 7;
  },
  valueOf() { return this; },
  toString() { return this === proxy ? "7" : "bad"; }
};
const proxy = new Proxy(target, {
  get(o, key, receiver) {
    if (receiver !== proxy) throw Error("wrong getter receiver");
    order.push(key === Symbol.toPrimitive ? "primitive" : key);
    return Reflect.get(o, key, receiver);
  }
});
if (proxy != 7) throw Error("custom conversion");
delete target[Symbol.toPrimitive];
if (proxy != 7 || order.join() !== "primitive,primitive,valueOf,toString")
  throw Error("ordinary conversion order");
console.log("loose equality ok");

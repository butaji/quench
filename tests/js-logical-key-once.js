const counts = { key: 0, rhs: 0, get: 0, set: 0 };
const key = { toString() { counts.key++; return 'x'; } };
const obj = {
  get x() { counts.get++; return 0; },
  set x(v) { counts.set++; this.last = v; }
};
obj[key] ||= (counts.rhs++, 7);
console.log(counts.key, counts.rhs, counts.get, counts.set, obj.last);

for (const op of ['&&=', '||=', '??=']) {
  let keyCalls = 0, rhsCalls = 0;
  const k = { [Symbol.toPrimitive]() { keyCalls++; return 'p'; } };
  const o = { p: op === '&&=' ? 0 : op === '||=' ? 0 : null };
  if (op === '&&=') o[k] &&= (rhsCalls++, 8);
  if (op === '||=') o[k] ||= (rhsCalls++, 8);
  if (op === '??=') o[k] ??= (rhsCalls++, 8);
  console.log(op, keyCalls, rhsCalls, o.p);
}

let order = [];
const badKey = { toString() { order.push('key'); return 'x'; } };
try { null[badKey] ||= (order.push('rhs'), 1); } catch (e) { order.push(e instanceof TypeError ? 'type' : 'other'); }
console.log(order.join(','));
